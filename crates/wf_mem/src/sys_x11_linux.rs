//! Xwayland: окно игры и его геометрия только запросами без побочных эффектов — свойства и геометрия
//! (ADR 0029). Без выбора событий, захватов, XTest и отправки событий; соединение живёт в потоке.

use std::cell::RefCell;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::ErrorKind;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, MapState, Window};
use x11rb::rust_connection::RustConnection;

struct X11 {
    conn: RustConnection,
    root: Window,
    client_list: Atom,
    active: Atom,
    pid: Atom,
    name: Atom,
    wm_name: Atom,
}

thread_local! {
    static X: RefCell<Option<X11>> = const { RefCell::new(None) };
}

/// Кандидат из `_NET_CLIENT_LIST` с уже прочитанными значениями (чистый выбор окна не знает про X11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub window: u64,
    pub title: Option<String>,
    pub pid: Option<u32>,
}

/// Окно игры: заголовок ровно `Warframe` и `_NET_WM_PID` равен `pid` (если задан); свёрнутое окно тоже
/// кандидат (как `IsWindowVisible` на Windows), состояние окна читает `window_minimized`.
/// Подходящих окон должно быть ровно одно.
pub(crate) fn select_game_window(candidates: Vec<Candidate>, pid: Option<u32>) -> Result<(u64, u32), String> {
    let found: Vec<_> = candidates.iter()
        .filter(|c| c.title.as_deref() == Some("Warframe") && c.pid.is_some_and(|o| pid.is_none_or(|p| p == o)))
        .collect();
    match found.as_slice() {
        [one] => Ok((one.window, one.pid.unwrap_or(0))),
        _ => Err(format!("Ожидалось одно окно Warframe, найдено {}; укажите --pid", found.len())),
    }
}

/// Каждый публичный вызов — короткий closure над соединением текущего потока; оборванное соединение сбрасывается.
fn with_x<T>(f: impl FnOnce(&X11) -> Result<T, ReplyError>) -> Result<T, String> {
    X.with(|x| {
        let mut slot = x.borrow_mut();
        if slot.is_none() { *slot = Some(X11::connect()?); }
        let result = f(slot.as_ref().unwrap());
        if matches!(result, Err(ReplyError::ConnectionError(_))) { *slot = None; }
        result.map_err(|e| e.to_string())
    })
}

/// Окно уничтожено (BadWindow) — штатная ситуация, а не сбой соединения.
fn dead(e: &ReplyError) -> bool { matches!(e, ReplyError::X11Error(x) if x.error_kind == ErrorKind::Window) }

/// Значение свойства окна сырыми байтами; `None` — свойство отсутствует или окно уже уничтожено.
fn property(x: &X11, window: Window, atom: Atom) -> Result<Option<Vec<u8>>, ReplyError> {
    match x.conn.get_property(false, window, atom, AtomEnum::ANY, 0, u32::MAX)?.reply() {
        Ok(r) => Ok((r.type_ != x11rb::NONE).then_some(r.value)),
        Err(e) if dead(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

fn prop_u32(x: &X11, window: Window, atom: Atom) -> Result<u32, ReplyError> {
    Ok(property(x, window, atom)?.and_then(|v| v.get(..4).and_then(|c| c.try_into().ok()).map(u32::from_le_bytes)).unwrap_or(0))
}

/// `_NET_WM_NAME` (UTF8_STRING), иначе `WM_NAME`.
fn title(x: &X11, window: Window) -> Result<Option<String>, ReplyError> {
    Ok(property(x, window, x.name)?.or(property(x, window, x.wm_name)?).map(|v| String::from_utf8_lossy(&v).into_owned()))
}

fn viewable(x: &X11, window: Window) -> Result<bool, ReplyError> {
    Ok(x.conn.get_window_attributes(window)?.reply()?.map_state == MapState::VIEWABLE)
}

impl X11 {
    /// Атомы берутся только существующие (`only_if_exists`): соединение ничего не создаёт на сервере.
    fn connect() -> Result<Self, String> {
        let (conn, screen) = x11rb::connect(None)
            .map_err(|e| format!("X11 недоступен (DISPLAY={}): {e}", std::env::var("DISPLAY").unwrap_or_default()))?;
        let atom = |name: &str| -> Result<Atom, String> {
            let atom = conn.intern_atom(true, name.as_bytes()).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom;
            if atom == x11rb::NONE { Err(format!("X11: нет атома {name} (нужен EWMH-менеджер окон)")) } else { Ok(atom) }
        };
        let this = Self {
            root: conn.setup().roots[screen].root,
            client_list: atom("_NET_CLIENT_LIST")?,
            active: atom("_NET_ACTIVE_WINDOW")?,
            pid: atom("_NET_WM_PID")?,
            name: atom("_NET_WM_NAME")?,
            wm_name: atom("WM_NAME")?,
            conn,
        };
        Ok(this)
    }
}

pub fn find_game_window(pid: Option<u32>) -> Result<(u64, u32), String> {
    let candidates = with_x(|x| {
        let clients = property(x, x.root, x.client_list)?.unwrap_or_default();
        let mut candidates = Vec::new();
        for w in clients.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())) {
            // Заголовок первым: чужим окнам хватает одного запроса.
            let title = match title(x, w)? { Some(t) if t == "Warframe" => Some(t), _ => continue };
            // Окно, умершее между списком и чтением свойств, остаётся без заголовка или PID и отсекается выбором.
            candidates.push(Candidate { window: w as u64, title, pid: Some(prop_u32(x, w, x.pid)?).filter(|p| *p != 0) });
        }
        Ok(candidates)
    })?;
    select_game_window(candidates, pid)
}

/// PID окна на переднем плане; 0 — активного окна нет или у него нет `_NET_WM_PID` (плейсхолдер KWin,
/// когда активно Wayland-окно).
pub fn active_window_pid() -> u32 {
    with_x(|x| {
        let active = prop_u32(x, x.root, x.active)?;
        Ok(if active == 0 { 0 } else { prop_u32(x, active, x.pid)? })
    }).unwrap_or(0)
}

/// `_NET_ACTIVE_WINDOW`, только если это настоящее окно клиента (есть `_NET_WM_PID`): когда активно
/// Wayland-окно, KWin держит плейсхолдер без PID. `None` — активного окна нет.
pub fn active_window_id() -> Option<u64> {
    with_x(|x| {
        let active = prop_u32(x, x.root, x.active)?;
        Ok((active != 0 && prop_u32(x, active, x.pid)? != 0).then_some(active as u64))
    }).ok().flatten()
}

/// `[x, y, ширина, высота]` окна в координатах корня: геометрия + сдвиг начала координат окна.
pub fn client_rect(window: u64) -> Result<[i32; 4], String> {
    with_x(|x| {
        let w = window as Window;
        let (g, t) = (x.conn.get_geometry(w)?.reply()?, x.conn.translate_coordinates(w, x.root, 0, 0)?.reply()?);
        Ok([t.dst_x as i32, t.dst_y as i32, g.width as i32, g.height as i32])
    })
}

/// Отображается ли окно (свёрнутое — нет); уничтоженное окно (BadWindow) — ошибка.
pub fn is_viewable(window: u64) -> Result<bool, String> {
    with_x(|x| viewable(x, window as Window))
}

/// `[ширина, высота]` корневого окна (размер экрана); `None` — X11 недоступен.
pub fn desktop_size() -> Option<(u32, u32)> {
    with_x(|x| {
        let g = x.conn.get_geometry(x.root)?.reply()?;
        Ok((g.width as u32, g.height as u32))
    }).ok()
}

/// Существует ли окно ещё (аналог `IsWindow`): уничтоженное окно (BadWindow) — `false`.
pub fn alive(window: u64) -> Result<bool, String> {
    with_x(|x| match viewable(x, window as Window) {
        Err(e) if dead(&e) => Ok(false),
        other => other.map(|_| true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_exactly_one_warframe_window_minimized_or_not() {
        let c = |window: u64, title: Option<&str>, pid: Option<u32>| Candidate { window, title: title.map(str::to_owned), pid };
        let decoys = [
            c(1, Some("Warframe Launcher"), Some(7)),
            c(2, Some("warframe"), Some(8)),
            c(3, Some("Warframe "), Some(8)),
            c(4, Some("Warframe"), None), // без `_NET_WM_PID` не подключиться
            c(5, None, Some(9)),
            c(6, Some("Steam"), Some(42)),
        ];
        let all = |games: &[Candidate]| decoys.iter().cloned().chain(games.iter().cloned()).collect();
        assert_eq!(select_game_window(all(&[]), None), Err("Ожидалось одно окно Warframe, найдено 0; укажите --pid".into()));
        // Состояние окна выбору безразлично (как `IsWindowVisible` на Windows): свёрнутое окно — тоже кандидат.
        let (minimized, restored) = (c(7, Some("Warframe"), Some(43)), c(8, Some("Warframe"), Some(42)));
        assert_eq!(select_game_window(all(&[minimized.clone()]), None), Ok((7, 43)));
        assert_eq!(select_game_window(all(&[restored.clone()]), None), Ok((8, 42)));
        let two = [minimized, restored];
        assert_eq!(select_game_window(all(&two), None), Err("Ожидалось одно окно Warframe, найдено 2; укажите --pid".into()));
        assert_eq!(select_game_window(all(&two), Some(42)), Ok((8, 42)));
        assert_eq!(select_game_window(all(&two), Some(77)), Err("Ожидалось одно окно Warframe, найдено 0; укажите --pid".into()));
    }

    /// Нужен X-сервер: запускать вручную; состояние хоста не проверяется.
    #[test]
    #[ignore]
    fn desktop_size_does_not_panic() {
        let _ = desktop_size();
    }
}
