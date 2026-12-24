use crate::json::{self, Json};
use crate::lunar_table::LUNAR;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const WEEKDAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
const LUNAR_MONTHS: [&str; 12] = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
const LUNAR_DAYS: [&str; 30] = [
    "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十", "十一", "十二", "十三", "十四", "十五",
    "十六", "十七", "十八", "十九", "二十", "廿一", "廿二", "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
];

#[derive(Clone, Debug)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl Date {
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
    pub fn from_iso(text: &str) -> Option<Date> {
        let parts: Vec<_> = text.get(..10).unwrap_or(text).split('-').collect();
        if parts.len() != 3 {
            return None;
        }
        Some(Date {
            y: parts[0].parse().ok()?,
            m: parts[1].parse().ok()?,
            d: parts[2].parse().ok()?,
        })
    }
}

#[derive(Clone)]
pub struct Marks {
    pub weekday: &'static str,
    pub rest: bool,
    pub work: bool,
    pub tag: String,
    pub holiday_name: String,
    pub festival: String,
    pub label: String,
    pub lunar: String,
    pub lunar_full: String,
}

#[derive(Clone)]
struct Holiday {
    name: String,
    off: bool,
}

pub struct CalendarData {
    holidays: HashMap<String, Holiday>,
}

impl CalendarData {
    pub fn load(dir: &Path) -> Self {
        let mut holidays = HashMap::new();
        if let Ok(entries) = fs::read_dir(dir) {
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&path) else { continue };
                let Some(Json::Obj(root)) = json::parse(&text) else { continue };
                let Some(Json::Arr(days)) = root.get("days") else { continue };
                for item in days {
                    let day = item.str_or("date", "");
                    if day.is_empty() {
                        continue;
                    }
                    holidays.insert(
                        day,
                        Holiday {
                            name: item.str_or("name", ""),
                            off: item.get("isOffDay").and_then(Json::as_bool).unwrap_or(false),
                        },
                    );
                }
            }
        }
        Self { holidays }
    }

    pub fn marks(&self, day: &Date) -> Marks {
        let key = day.iso();
        let holiday = self.holidays.get(&key);
        let lunar = lunar_info(day);
        let wd = weekday(day);
        let weekend = wd >= 5;
        let mut rest = false;
        let mut work = false;
        let mut tag = String::new();
        let mut name = String::new();
        if let Some(h) = holiday {
            name = h.name.clone();
            if h.off {
                rest = true;
                tag = "休".into();
            } else {
                work = true;
                tag = "班".into();
            }
        } else if weekend {
            rest = true;
        }
        let festival = lunar.festival.clone();
        let label = if !festival.is_empty() {
            festival.clone()
        } else if holiday.map(|h| h.off).unwrap_or(false) {
            name.clone()
        } else {
            String::new()
        };
        Marks {
            weekday: WEEKDAYS[wd as usize],
            rest,
            work,
            tag,
            holiday_name: name,
            festival,
            label,
            lunar: lunar.text,
            lunar_full: lunar.full,
        }
    }
}

struct Lunar {
    text: String,
    full: String,
    festival: String,
}

fn lunar_at(day: &Date) -> Option<(u8, u8, bool)> {
    let idx = days_from_civil(day.y, day.m, day.d) - days_from_civil(2000, 1, 1);
    if idx < 0 || idx as usize >= LUNAR.len() {
        return None;
    }
    let row = LUNAR[idx as usize];
    Some((row[0], row[1], row[2] != 0))
}

fn lunar_info(day: &Date) -> Lunar {
    let Some((month, lday, leap)) = lunar_at(day) else {
        return Lunar {
            text: String::new(),
            full: String::new(),
            festival: String::new(),
        };
    };
    let month_name = format!("{}{}月", if leap { "闰" } else { "" }, LUNAR_MONTHS[(month as usize).saturating_sub(1).min(11)]);
    let text = if lday == 1 {
        month_name.clone()
    } else {
        LUNAR_DAYS[(lday as usize).saturating_sub(1).min(29)].to_string()
    };
    let full = format!("{}{}", month_name, LUNAR_DAYS[(lday as usize).saturating_sub(1).min(29)]);
    let mut festival = String::new();
    if !leap {
        festival = match (month, lday) {
            (1, 1) => "春节",
            (1, 15) => "元宵",
            (2, 2) => "龙抬头",
            (5, 5) => "端午",
            (7, 7) => "七夕",
            (7, 15) => "中元",
            (8, 15) => "中秋",
            (9, 9) => "重阳",
            (12, 8) => "腊八",
            (12, 23) => "小年",
            _ => "",
        }
        .to_string();
        let next = add_days(day, 1);
        if let Some((nm, nd, nleap)) = lunar_at(&next) {
            if nm == 1 && nd == 1 && !nleap {
                festival = "除夕".into();
            }
        }
    }
    if qingming(day.y).map(|q| q.y == day.y && q.m == day.m && q.d == day.d).unwrap_or(false) && festival.is_empty() {
        festival = "清明".into();
    }
    if festival.is_empty() {
        festival = match (day.m, day.d) {
            (1, 1) => "元旦",
            (2, 14) => "情人节",
            (3, 8) => "妇女节",
            (3, 12) => "植树节",
            (5, 1) => "劳动节",
            (5, 4) => "青年节",
            (6, 1) => "儿童节",
            (7, 1) => "建党节",
            (8, 1) => "建军节",
            (9, 10) => "教师节",
            (10, 1) => "国庆节",
            _ => "",
        }
        .to_string();
    }
    Lunar { text, full, festival }
}

fn qingming(year: i32) -> Option<Date> {
    if year < 2000 || year > 2099 {
        return None;
    }
    let leap = (year - 2000) / 4;
    let value = (0.2422 * (year - 2000) as f64 + 4.81) as i32 - leap;
    let d = if (1..=30).contains(&value) { value as u32 } else { 4 };
    Some(Date { y: year, m: 4, d })
}

pub fn days_between(from: &Date, to: &Date) -> i64 {
    days_from_civil(to.y, to.m, to.d) - days_from_civil(from.y, from.m, from.d)
}

fn weekday(day: &Date) -> u32 {
    // 2000-01-01 was Saturday. Monday=0.
    let z = days_from_civil(day.y, day.m, day.d);
    ((z + 3).rem_euclid(7)) as u32
}

pub fn month_cells(year: i32, month: u32) -> Vec<Date> {
    let first = Date { y: year, m: month, d: 1 };
    let lead = weekday(&first);
    let start = add_days(&first, -(lead as i32));
    let mut cells = Vec::with_capacity(42);
    let mut cur = start;
    for _ in 0..42 {
        cells.push(cur.clone());
        cur = add_days(&cur, 1);
    }
    // Trim a trailing all-next-month week when the month fits in 5 weeks.
    if cells[35].m != month {
        cells.truncate(35);
    }
    cells
}

pub fn add_days(day: &Date, delta: i32) -> Date {
    let z = days_from_civil(day.y, day.m, day.d) + delta as i64;
    civil_from_days(z)
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let mut y = y as i64;
    let m = m as i64;
    let d = d as i64;
    y -= if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> Date {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    y += if m <= 2 { 1 } else { 0 };
    Date {
        y: y as i32,
        m: m as u32,
        d: d as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn today_lunar() {
        let day = Date { y: 2026, m: 12, d: 22 };
        let info = lunar_info(&day);
        assert_eq!(info.full, "冬月十四");
        assert_eq!(weekday(&day), 1);
    }
}
