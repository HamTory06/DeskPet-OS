//! Offline touch input. Pinyin data is loaded lazily, never on Korean/Latin startup.
use pinyin::ToPinyinMulti;
use std::{collections::HashMap, sync::OnceLock};

pub const KANA: [&str; 5] = [
    "あかさたなはまやらわ",
    "いきしちにひみゆりを",
    "うくすつぬふむよるん",
    "えけせてねへめーれ゛",
    "おこそとのほも小ろ゜",
];

pub fn katakana(c: char) -> char {
    if ('ぁ'..='ゖ').contains(&c) {
        char::from_u32(c as u32 + 0x60).unwrap_or(c)
    } else {
        c
    }
}
pub fn kana_change(c: char, key: char) -> Option<char> {
    let other = ('ァ'..='ヶ').contains(&c);
    let base = if other {
        char::from_u32(c as u32 - 0x60)?
    } else {
        c
    };
    let rows=match key{
        '小'=>"あぁ いぃ うぅ えぇ おぉ やゃ ゆゅ よょ つっ わゎ かゕ けゖ",
        '゛'=>"かが きぎ くぐ けげ こご さざ しじ すず せぜ そぞ ただ ちぢ つづ てで とど はば ひび ふぶ へべ ほぼ うゔ",
        '゜'=>"はぱ ひぴ ふぷ へぺ ほぽ",
        _=>return None,
    };
    for pair in rows.split_whitespace() {
        let mut chars = pair.chars();
        let left = chars.next()?;
        let right = chars.next()?;
        let ch = if base == left {
            right
        } else if base == right {
            left
        } else {
            continue;
        };
        return Some(if other { katakana(ch) } else { ch });
    }
    None
}

const WORDS: [(&str, &str); 41] = [
    ("nihao", "你好"),
    ("xiexie", "谢谢"),
    ("zaoshang", "早上"),
    ("zaoshanghao", "早上好"),
    ("jintian", "今天"),
    ("mingtian", "明天"),
    ("zuotian", "昨天"),
    ("shangwu", "上午"),
    ("xiawu", "下午"),
    ("wanshang", "晚上"),
    ("tianqi", "天气"),
    ("yusan", "雨伞"),
    ("tixing", "提醒"),
    ("naozhong", "闹钟"),
    ("dingshiqi", "定时器"),
    ("daiban", "待办"),
    ("huiyi", "会议"),
    ("huijian", "会见"),
    ("richeng", "日程"),
    ("jihuabiao", "计划表"),
    ("naoling", "闹铃"),
    ("beiwanglu", "备忘录"),
    ("biji", "笔记"),
    ("xinwen", "新闻"),
    ("jianbao", "简报"),
    ("sousuo", "搜索"),
    ("shijian", "时间"),
    ("jizhu", "记住"),
    ("wenjian", "文件"),
    ("shangban", "上班"),
    ("xiaban", "下班"),
    ("fenzhong", "分钟"),
    ("xiaoshi", "小时"),
    ("kaishi", "开始"),
    ("shezhi", "设置"),
    ("lianjie", "连接"),
    ("shanghai", "上海"),
    ("beijing", "北京"),
    ("zhongguo", "中国"),
    ("zhongwen", "中文"),
    ("momo", "莫莫"),
];
const COMMON:&str="的一是不了在人有我他这为之大来以个中上们到说国和地也子时道出而要于就下得可你年生自会那后能对着事其里所去行过家天作成日好小多都然没心但看起发当听见只问着经十爱子开门近全主百前外头总点打儿今明昨午早晚回晚学上班公司明安等们时气电忘记时间天气会议马上命令请提交办信息件发新定分钟秒后个小时周星期每再早晚年月几号想有了可以不要知道告诉活动日程本地校场站下一次吃饭出门回家带伞雨下雪提到内容记录联想计划资料你好谢谢莫准备中文天三四五六七八九两整零点半刻电话工作早间新闻主要简报查询查看删除修改添加生日买咖啡运动开始结束提醒安排任务记忆播放音乐语言中文笔记和陈张王刘李赵";
type Table = HashMap<&'static str, Vec<char>>;
fn table() -> &'static Table {
    static INDEX: OnceLock<Table> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map = Table::with_capacity(435);
        for c in COMMON.chars().chain('\u{4e00}'..='\u{9fff}') {
            if let Some(readings) = c.to_pinyin_multi() {
                for sound in readings {
                    let characters = map.entry(sound.plain()).or_default();
                    if !characters.contains(&c) {
                        characters.push(c)
                    }
                }
            }
        }
        map
    })
}
#[derive(Default)]
pub struct Pinyin {
    pub letters: String,
    pub results: Vec<(String, usize)>,
    pub page: usize,
}
impl Pinyin {
    pub fn refresh(&mut self) {
        self.results.clear();
        self.page = 0;
        if self.letters.is_empty() {
            return;
        }
        let mut candidates = Vec::new();
        for (s, word) in WORDS {
            if self.letters.starts_with(s) {
                candidates.push((word.to_owned(), s.len()))
            }
        }
        candidates.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        self.results = candidates;
        for end in (1..=self.letters.len().min(6)).rev() {
            if let Some(row) = table().get(&self.letters[..end]) {
                self.results
                    .extend(row.iter().map(|&c| (c.to_string(), end)));
                break;
            }
        }
    }
    pub fn erase(&mut self) {
        self.letters.pop();
        self.refresh()
    }
    pub fn insert(&mut self, c: char) {
        if self.letters.len() < 32 && c.is_ascii_alphabetic() {
            self.letters.push(c.to_ascii_lowercase());
            self.refresh()
        }
    }
    pub fn clear(&mut self) {
        self.letters.clear();
        self.refresh()
    }
    pub fn selected(&mut self, index: usize) -> Option<String> {
        let (text, count) = self.results.get(index)?.clone();
        self.letters.drain(..count);
        self.refresh();
        Some(text)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kana_and_diacritics() {
        assert_eq!(kana_change('か', '゛'), Some('が'));
        assert_eq!(kana_change('ハ', '゜'), Some('パ'));
        assert_eq!(kana_change('つ', '小'), Some('っ'));
        assert_eq!(kana_change('ョ', '小'), Some('ヨ'));
        assert_eq!(katakana('も'), 'モ');
    }
    #[test]
    fn tones_candidates_and_multiple_readings() {
        let mut p = Pinyin::default();
        for c in "nihaotianqi".chars() {
            p.insert(c)
        }
        assert_eq!(p.selected(0).unwrap(), "你好");
        assert_eq!(p.selected(0).unwrap(), "天气");
        assert!(table()["xing"].contains(&'行') && table()["hang"].contains(&'行'));
        assert!(table().len() > 390);
        assert!(table().values().map(Vec::len).sum::<usize>() > 20000)
    }
}
