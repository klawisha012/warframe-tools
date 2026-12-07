//! Linux-бэкенд чтения памяти игры: только одиночные `process_vm_readv(2)` и одно пассивное чтение
//! `/proc/<pid>/maps` при подключении (ADR 0029, «Правило доступа к игре»). Без ptrace и `/proc/<pid>/mem`.

use std::fs;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

type R<T> = Result<T, String>;

pub(crate) struct MapEntry {
    pub start: u64,
    pub path: PathBuf,
    pub readable: bool,
}

pub struct Proc {
    pid: u32,
    maps: Vec<MapEntry>,
}

/// `/proc/<pid>/maps`: `start-end perms offset dev inode path`; путь может содержать пробелы или отсутствовать.
pub(crate) fn parse_maps(text: &str) -> Vec<MapEntry> {
    text.lines().filter_map(|line| {
        let mut f = line.splitn(6, ' ');
        let (start, _) = f.next()?.split_once('-')?;
        Some(MapEntry {
            start: u64::from_str_radix(start, 16).ok()?,
            readable: f.next()?.starts_with('r'),
            path: PathBuf::from(f.nth(3).unwrap_or("").trim_start()),
        })
    }).collect()
}

/// `SizeOfImage` из PE32+-заголовка: `MZ` → `e_lfanew` → `PE\0\0` → magic `0x20b` → опциональный заголовок +56.
pub(crate) fn size_of_image(pe: &[u8]) -> Option<u64> {
    if pe.get(..2)? != b"MZ" { return None; }
    let e_lfanew = u32::from_le_bytes(pe.get(0x3C..0x40)?.try_into().ok()?) as usize;
    if pe.get(e_lfanew..e_lfanew + 4)? != b"PE\0\0" { return None; }
    let opt = e_lfanew + 24;
    if u16::from_le_bytes(pe.get(opt..opt + 2)?.try_into().ok()?) != 0x20b { return None; }
    Some(u32::from_le_bytes(pe.get(opt + 56..opt + 60)?.try_into().ok()?) as u64)
}

impl Proc {
    pub fn open(pid: u32) -> R<Self> {
        let maps = fs::read_to_string(format!("/proc/{pid}/maps"))
            .map_err(|_| format!("Не удалось открыть процесс {pid} (права или игра закрыта)"))?;
        let this = Self { pid, maps: parse_maps(&maps) };
        // Предпроверка прав по первому читаемому отображению: иначе EPERM всплыл бы позже без объяснения причины.
        if let Some(first) = this.maps.iter().find(|m| m.readable) {
            this.read_into(first.start, &mut [0u8; 8])?;
        }
        Ok(this)
    }

    pub fn read_into(&self, address: u64, out: &mut [u8]) -> R<()> {
        if address == 0 { return Err("null pointer".into()); }
        let (local, remote) = (
            libc::iovec { iov_base: out.as_mut_ptr().cast(), iov_len: out.len() },
            libc::iovec { iov_base: address as usize as *mut _, iov_len: out.len() },
        );
        // Безопасно: ядро пишет не больше `out.len()` байт и только в `out`; со стороны игры только чтение.
        let got = unsafe {
            libc::syscall(
                libc::SYS_process_vm_readv,
                self.pid as libc::c_long,
                &local as *const libc::iovec,
                1 as libc::c_ulong,
                &remote as *const libc::iovec,
                1 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        };
        // `errno` читается сразу после сбойного вызова, до любых других обращений к libc.
        if got != out.len() as libc::c_long {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) {
                let scope = fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope")
                    .map_or_else(|_| "?".into(), |s| s.trim().to_owned());
                return Err(format!(
                    "чтение памяти процесса {} запрещено (EPERM, kernel.yama.ptrace_scope={scope}); \
                     игра должна быть запущена через Proton/GE-Proton (Steam Runtime Tools)",
                    self.pid
                ));
            }
            return Err(format!("cannot read {} bytes at {address:#x}", out.len()));
        }
        Ok(())
    }

    /// Host-путь к образу игры: `/proc/<pid>/exe` ведёт на wine-загрузчик, поэтому путь берётся из `maps`.
    pub fn exe_path(&self) -> R<String> {
        self.entry("Warframe.x64.exe")
            .map(|e| e.path.to_string_lossy().into_owned())
            .ok_or_else(|| "Не удалось определить exe игры".into())
    }

    /// `(база, размер)`: база — минимальный `start` среди отображений с таким базенным именем (без учёта регистра;
    /// в `maps` есть обманки, лишь содержащие имя в пути), размер — `SizeOfImage` из PE-заголовка файла.
    pub fn module_info(&self, name: &str) -> R<(u64, u64)> {
        let entry = self.entry(name).ok_or_else(|| format!("Модуль {name} не найден"))?;
        let mut head = Vec::new();
        std::fs::File::open(&entry.path)
            .and_then(|mut f| (&mut f).take(0x1000).read_to_end(&mut head))
            .map_err(|e| format!("Не удалось прочитать {}: {e}", entry.path.display()))?;
        size_of_image(&head)
            .map(|size| (entry.start, size))
            .ok_or_else(|| format!("Некорректный PE-заголовок {}", entry.path.display()))
    }

    fn entry(&self, name: &str) -> Option<&MapEntry> {
        self.maps.iter()
            .filter(|m| m.path.file_name().is_some_and(|n| n.as_bytes().eq_ignore_ascii_case(name.as_bytes())))
            .min_by_key(|m| m.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAPS: &str = "\
11900000-12797000 r--s 00000000 00:24 22763299   /home/u/.local/share/bottles/warframe/cache/vkd3d_shader/vkd3d-proton.Warframe.x64.exe.cache
140000000-140001000 r--p 00000000 00:24 24008547   /home/u/bottles/warframe/drive_c/warframe/Warframe/Downloaded/Public/Warframe.x64.exe
140001000-141000000 r-xp 00001000 00:24 24008547   /home/u/bottles/warframe/drive_c/warframe/Warframe/Downloaded/Public/Warframe.x64.exe
00020000-00022000 ---p 00000000 00:00 0
7f000000-7f001000 r--p 00000000 00:24 1            /opt/My Games/physx.dll
7f002000-7f003000 rw-p 00001000 00:24 2            /opt/My Games/PhysX.dll
7ffff000-7ffff100 r--p 00000000 00:00 0            [stack]
";

    #[test]
    fn maps_pick_lowest_exact_basename_ignoring_case_and_decoys() {
        let proc = Proc { pid: 1, maps: parse_maps(MAPS) };
        assert_eq!(proc.maps.len(), 7);
        assert_eq!((proc.maps[3].path.as_os_str().as_bytes(), proc.maps[3].readable), (b"".as_slice(), false));
        assert!(proc.maps[1].readable && proc.maps[6].path.to_str() == Some("[stack]"));
        assert_eq!(proc.entry("Warframe.x64.exe").unwrap().start, 0x140000000);
        assert_eq!(proc.entry("warframe.X64.EXE").unwrap().path, PathBuf::from("/home/u/bottles/warframe/drive_c/warframe/Warframe/Downloaded/Public/Warframe.x64.exe"));
        assert_eq!(proc.entry("PhysX.dll").unwrap().start, 0x7f000000);
        assert_eq!(proc.entry("PhysX.dll").unwrap().path, PathBuf::from("/opt/My Games/physx.dll"));
        assert!(proc.maps.iter().any(|m| m.path.file_name().is_some_and(|n| n == "vkd3d-proton.Warframe.x64.exe.cache")));
        assert!(proc.entry("PhysX").is_none() && proc.entry("x64.exe").is_none());
    }

    #[test]
    fn size_of_image_parses_only_pe32plus() {
        let mut pe = vec![0u8; 0x100];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x98..0x9A].copy_from_slice(&0x20bu16.to_le_bytes());
        pe[0x98 + 56..0x98 + 60].copy_from_slice(&0x2cd9000u32.to_le_bytes());
        assert_eq!(size_of_image(&pe), Some(0x2cd9000));
        pe[0x98..0x9A].copy_from_slice(&0x10bu16.to_le_bytes()); // PE32, не PE32+
        assert_eq!(size_of_image(&pe), None);
        pe[0x98..0x9A].copy_from_slice(&0x20bu16.to_le_bytes());
        pe[0x80..0x82].copy_from_slice(b"XX");
        assert_eq!(size_of_image(&pe), None);
        pe[0x80..0x82].copy_from_slice(b"PE");
        assert_eq!(size_of_image(&pe[..0x98 + 59]), None); // SizeOfImage обрезан
        assert_eq!(size_of_image(&pe[..0x40]), None);
        pe[0x3C..0x40].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert_eq!(size_of_image(&pe), None);
    }

    /// Настоящий `process_vm_readv` на самом тестовом процессе: чужая память здесь не нужна.
    #[test]
    fn reads_own_memory_and_reports_failures() {
        let proc = Proc::open(std::process::id()).unwrap();
        let value: u64 = 0x0123_4567_89AB_CDEF;
        let mut buf = [0u8; 8];
        proc.read_into(&value as *const u64 as u64, &mut buf).unwrap();
        assert_eq!(u64::from_le_bytes(buf), value);
        assert_eq!(proc.read_into(0, &mut buf), Err("null pointer".into()));
        assert_eq!(proc.read_into(8, &mut buf), Err("cannot read 8 bytes at 0x8".into()));
        assert_eq!(proc.read_into(&value as *const u64 as u64, &mut []), Ok(()));
        assert_eq!(proc.module_info("no-such-module.dll"), Err("Модуль no-such-module.dll не найден".into()));
        assert!(proc.entry("libc.so.6").is_some());
    }

    /// Yama scope 1 отказывает в чтении процессу того же пользователя, не являющемуся потомком: важен текст диагностики.
    #[test]
    fn open_reports_eperm_for_non_descendant_under_yama_scope_1() {
        let pidfile = std::env::temp_dir().join(format!("wf_mem-eperm-{}.pid", std::process::id()));
        // `sleep` осиротеет после выхода `sh` и перестанет быть потомком теста.
        std::process::Command::new("sh").args(["-c", "sleep 30 & echo $! > \"$1\"", "sh"]).arg(&pidfile).status().unwrap();
        let pid: u32 = std::fs::read_to_string(&pidfile).unwrap().trim().parse().unwrap();
        std::fs::remove_file(&pidfile).ok();
        let scope = fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope").unwrap();
        let opened = Proc::open(pid);
        std::process::Command::new("kill").args(["-9", &pid.to_string()]).status().ok();
        match scope.trim() {
            "1" => {
                let err = opened.err().expect("Yama scope 1 must refuse a non-descendant");
                assert!(err.contains("EPERM") && err.contains("ptrace_scope=1"), "{err}");
            }
            "0" => if let Err(err) = opened { panic!("scope 0 must allow the read: {err}") },
            other => panic!("unexpected kernel.yama.ptrace_scope={other}"),
        }
    }
}
