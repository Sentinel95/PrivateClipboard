use super::*;

// The view holds original item positions. Neither keywords nor search results
// are written to the database. Current, unsaved text stays outside searches.
#[derive(Default)]
pub(super) struct Search {
    pub(super) query: String,
    hits: Vec<usize>,
}
impl Search {
    pub(super) fn active(&self) -> bool {
        !self.query.is_empty()
    }
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(super) fn refresh(&mut self, items: &[Entry]) {
        self.hits.clear();
        if !self.active() {
            return;
        }
        let needle = self.query.to_lowercase();
        self.hits
            .extend(items.iter().enumerate().filter_map(|(i, e)| match e {
                Entry::Text(s) if s.to_lowercase().contains(&needle) => Some(i),
                _ => None,
            }));
    }
    // The Windows edit control owns the selection, undo and text input.
    pub(super) fn replace(&mut self, query: String, items: &[Entry]) {
        self.query = query;
        self.refresh(items);
    }
    pub(super) fn len(&self, live: &LiveView, saved: usize) -> usize {
        if self.active() {
            self.hits.len()
        } else {
            live.count(saved)
        }
    }
    pub(super) fn at(
        &self,
        live: &LiveView,
        saved: usize,
        index: usize,
        revision: u64,
    ) -> Option<Target> {
        if self.active() {
            return self
                .hits
                .get(index)
                .copied()
                .filter(|i| *i < saved)
                .map(|i| Target::Entry(i, revision));
        }
        (index < live.count(saved)).then(|| live.at(index, revision))
    }
    pub(super) fn preview(&self, text: &str) -> String {
        if self.active() && text.chars().nth(100).is_some() {
            let needle = self.query.to_lowercase();
            if let Some(offset) = text.to_lowercase().find(&needle) {
                let mut lower = 0;
                let mut pos = 0;
                for (i, c) in text.char_indices() {
                    if lower >= offset {
                        pos = i;
                        break;
                    }
                    lower += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                }
                if let Some((start, _)) = text[..pos].char_indices().rev().nth(28) {
                    return format!("…{}", preview(&text[start..]));
                }
            }
        }
        display_text(text)
    }
}
pub(super) fn text_area(x: i32, y: i32, has_query: bool) -> bool {
    (14..if has_query { 348 } else { WIDTH - 14 }).contains(&x) && (78..116).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_uses_full_text_and_original_positions_even_with_now_row() {
        let mut items = vec![
            "first".into(),
            format!("{}🦀 HéLLo & test", "z".repeat(900)).into(),
            "another héllo".into(),
        ];
        let mut live = LiveView::default();
        live.request(7);
        live.present(7, true, "héllo".into(), &items);
        let mut s = Search::default();
        s.replace("HÉLLO".into(), &items);
        assert_eq!(s.len(&live, 3), 2);
        assert_eq!(s.at(&live, 3, 0, 9), Some(Target::Entry(1, 9)));
        assert_eq!(s.at(&live, 3, 1, 9), Some(Target::Entry(2, 9)));
        let Entry::Text(text) = &items[1] else {
            panic!()
        };
        assert!(s.preview(text).contains("HéLLo"));
        items.insert(0, "new héllo".into());
        s.refresh(&items);
        assert_eq!(s.at(&live, 4, 2, 10), Some(Target::Entry(3, 10)));
        s.replace("HÉLLOx".into(), &items);
        assert_eq!(s.at(&live, 4, 0, 10), None);
        s.replace("HÉLLO".into(), &items);
        assert_eq!(s.len(&live, 4), 3);
        s.reset();
        assert_eq!(s.at(&live, 4, 0, 10), Some(Target::Current(7)));
        s.replace("🦀".into(), &items);
        assert_eq!(s.hits, [2]);
        s.replace(String::new(), &items);
        assert!(!s.active());
    }

    #[test]
    fn replacing_a_selection_recomputes_the_results() {
        let items = vec!["hello".into(), "hôtel".into(), "WORLD".into()];
        let mut s = Search::default();
        for (term, expected) in [
            ("h", vec![0, 1]),
            ("world", vec![2]),
            ("hôtel", vec![1]),
            ("", vec![]),
        ] {
            s.replace(term.into(), &items);
            assert_eq!(s.hits, expected);
        }
    }
    #[test]
    fn horizontal_scroll_preserves_the_keyword() {
        let query = format!("{}界🦀&", "w".repeat(1000));
        let mut s = Search::default();
        s.replace(query.clone(), &["界🦀&".into(), query.clone().into()]);
        assert_eq!(s.query, query);
        assert_eq!(s.hits, [1]);
    }
    #[test]
    fn field_pointer_stops_before_the_clear_button() {
        assert!(text_area(27, 97, false));
        assert!(text_area(365, 97, false));
        assert!(!text_area(365, 97, true));
        assert!(!text_area(24, 116, true));
        assert!(!text_area(8, 97, false));
    }
}
