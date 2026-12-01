//! Пресеты отрисовки: выбранные типы, категории и редкость под именем (например, по миссии).
//! Файл `%APPDATA%\warframe-overlay\presets.txt`, строка на пресет:
//! `имя \t режим(h|e) \t редкость(4 цифры 0/1) \t точные типы \t иерархия \t категории` (списки через запятую).
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String, pub hierarchy_mode: bool, pub rarity: [bool; 4],
    pub exact: HashSet<String>, pub hierarchy: HashSet<String>, pub categories: HashSet<String>,
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("warframe-overlay").join("presets.txt"))
}

/// Имена типов движка не содержат табуляций и запятых; в имени пресета их заменяем пробелом.
pub fn clean_name(name: &str) -> String {
    name.replace(['\t', '\n', '\r', ','], " ").trim().to_owned()
}

fn join(set: &HashSet<String>) -> String {
    let mut v: Vec<_> = set.iter().map(String::as_str).collect();
    v.sort();
    v.join(",")
}

fn split(s: &str) -> HashSet<String> {
    s.split(',').filter(|x| !x.is_empty()).map(String::from).collect()
}

pub fn format(presets: &[Preset]) -> String {
    presets.iter().map(|p| format!("{}\t{}\t{}\t{}\t{}\t{}\n", p.name, if p.hierarchy_mode { "h" } else { "e" },
        p.rarity.map(|r| if r { '1' } else { '0' }).iter().collect::<String>(),
        join(&p.exact), join(&p.hierarchy), join(&p.categories))).collect()
}

/// Повреждённые строки пропускаются, остальные пресеты читаются.
pub fn parse(text: &str) -> Vec<Preset> {
    text.lines().filter_map(|line| {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 6 || f[0].is_empty() || f[2].len() != 4 { return None; }
        let r: Vec<char> = f[2].chars().collect();
        Some(Preset { name: f[0].to_owned(), hierarchy_mode: f[1] == "h", rarity: std::array::from_fn(|i| r[i] == '1'),
                      exact: split(f[3]), hierarchy: split(f[4]), categories: split(f[5]) })
    }).collect()
}

pub fn load() -> Vec<Preset> {
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_default()
}

/// Пишем во временный файл и переименовываем, чтобы сбой записи не стёр сохранённые пресеты.
pub fn save(presets: &[Preset]) -> Result<(), String> {
    let path = path().ok_or("не задана переменная APPDATA")?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, format(presets)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bad_lines_are_skipped() {
        let p = Preset { name: clean_name(" Миссия, 1999\t"), hierarchy_mode: false, rarity: [true, false, true, true],
            exact: ["LASxSafeDepositCaseMergedDeco".into(), "1999ResourceRareAContainer".into()].into(),
            hierarchy: HashSet::new(), categories: ["safes".into()].into() };
        assert_eq!(p.name, "Миссия  1999");
        let text = format(&[p.clone()]) + "мусор\nx\th\t11\t\t\t\n";
        assert_eq!(parse(&text), vec![p]);
    }
}
