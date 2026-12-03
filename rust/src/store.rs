//! 홈 탭(추천 / 팔로잉)마다, 사람마다 따로 두는 트윗 목록과 선택 위치. 최신 트윗이 위(0번).
use std::collections::HashSet;

use crate::tweet::Tweet;

fn key_of(t: &Tweet) -> String {
    format!("{}:{}", t.id, t.retweeted_by.as_deref().unwrap_or(""))
}

#[derive(Default)]
pub struct Timeline {
    pub tweets: Vec<Tweet>,
    /// 선택한 트윗의 위치
    pub selected: usize,
    /// 화면 맨 위에 보이는 트윗의 위치
    pub top: usize,
    keys: HashSet<String>,
}

impl Timeline {
    /// 중복을 빼고 시간순(최신 → 과거)으로 끼워 넣는다. 선택한 트윗은 그대로 선택된 채로 남는다. 새로 추가한 수를 돌려준다
    pub fn add(&mut self, list: Vec<Tweet>) -> usize {
        let fresh: Vec<Tweet> = list.into_iter().filter(|t| self.keys.insert(key_of(t))).collect();
        if fresh.is_empty() {
            return 0;
        }
        let added = fresh.len();
        let selected_key = self.tweets.get(self.selected).map(key_of);
        let top_key = self.tweets.get(self.top).map(key_of);
        self.tweets.extend(fresh);
        // 안정 정렬: 시각이 같으면 원래 순서
        self.tweets.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        let index_of =
            |k: &Option<String>| k.as_ref().and_then(|k| self.tweets.iter().position(|t| &key_of(t) == k)).unwrap_or(0);
        self.selected = index_of(&selected_key);
        self.top = index_of(&top_key).min(self.selected);
        added
    }

    pub fn move_by(&mut self, delta: i64) {
        let last = self.tweets.len().saturating_sub(1) as i64;
        self.selected = (self.selected as i64 + delta).clamp(0, last.max(0)) as usize;
    }

    pub fn current(&self) -> Option<&Tweet> {
        self.tweets.get(self.selected)
    }

    pub fn at_end(&self) -> bool {
        self.selected + 1 >= self.tweets.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::tests::tweet;

    fn at(id: &str, ms: i64) -> Tweet {
        Tweet { created_at: ms, ..tweet(id, "a", id) }
    }

    #[test]
    fn newest_on_top_no_duplicates_selection_follows_tweet() {
        let mut tl = Timeline::default();
        assert_eq!(tl.add(vec![at("2", 20), at("1", 10)]), 2);
        tl.move_by(1);
        assert_eq!(tl.current().unwrap().id, "1");
        assert_eq!(tl.add(vec![at("3", 30), at("2", 20)]), 1);
        let ids: Vec<_> = tl.tweets.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["3", "2", "1"]);
        assert_eq!(tl.current().unwrap().id, "1");
        assert!(tl.at_end());
        tl.move_by(-10);
        assert_eq!(tl.selected, 0);
        // 같은 트윗이라도 리트윗한 사람이 다르면 따로
        let mut rt = at("3", 30);
        rt.retweeted_by = Some("b".into());
        assert_eq!(tl.add(vec![rt]), 1);
    }
}
