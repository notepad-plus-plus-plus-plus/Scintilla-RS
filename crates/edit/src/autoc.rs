//! AutoComplete state (upstream `ScintillaBase`'s `AutoCompletion`): the
//! engine stores the list and selection; a real UI lives in the host. The
//! SCN_* notification codes are in [`crate::notification`].

use crate::notification::AutoCNotification;

/// The AutoComplete state machine.
#[derive(Debug)]
pub struct AutoComplete {
    /// Whether a list is currently shown.
    pub active: bool,
    /// The items shown (upstream splits the list on the separator).
    pub list: Vec<String>,
    /// Index of the currently selected item.
    pub current: usize,
    /// The position where the typed prefix started (upstream `posStart`).
    pub pos_start: usize,
    /// `SCI_AUTOCSETSEPARATOR` value (default ' ').
    pub separator: char,
    /// `SCI_AUTOCSETIGNORECASE`.
    pub ignore_case: bool,
    /// `SCI_AUTOCSETCANCELATSTART` (default true).
    pub cancel_at_start: bool,
    /// `SCI_AUTOCSETCHOOSESINGLE`.
    pub choose_single: bool,
    /// `SCI_AUTOCSETAUTOHIDE` (default true).
    pub auto_hide: bool,
    /// `SCI_AUTOCSETFILLUPS` characters.
    pub fillups: String,
    /// `SCI_AUTOCSTOPS` characters.
    pub stops: String,
    /// The type given to `SCI_USERLISTSHOW`.
    pub list_type: i32,
    /// `SCI_AUTOCSETORDER` (upstream `SC_ORDER_*`).
    pub order: i32,
    /// `SCI_AUTOCSETSTYLE` style index for the list.
    pub style: i32,
    /// `SCI_AUTOCSETOPTIONS` bits (`SC_AUTOC_*`).
    pub options: i32,
    /// `SCI_AUTOCSETDROPRESTOFWORD`.
    pub drop_rest_of_word: bool,
    /// `SCI_AUTOCSETTYPESEPARATOR` (default '?' upstream).
    pub type_separator: char,
    /// `SCI_AUTOCSETMAXWIDTH` (0 = automatic).
    pub max_width: isize,
    /// `SCI_AUTOCSETMAXHEIGHT` (0 = automatic; default 5 upstream).
    pub max_height: isize,
    /// `SCI_AUTOCSETIMAGESCALE` percent (100 = unscaled).
    pub image_scale: isize,
    /// `SCI_AUTOCSETMULTI` (`SC_MULTIAUTO_*`).
    pub multi: i32,
    /// `SCI_AUTOCSETCASEINSENSITIVEBEHAVIOUR` (`SC_CASEINSENSITIVEBEHAVIOUR_*`).
    pub case_insensitive_behaviour: i32,
    /// Registered `SCI_REGISTERIMAGE` XPM images by name.
    pub images: std::collections::BTreeMap<String, Vec<u8>>,
}

impl Default for AutoComplete {
    fn default() -> Self {
        Self {
            active: false,
            list: Vec::new(),
            current: 0,
            pos_start: 0,
            separator: ' ',
            ignore_case: false,
            cancel_at_start: true,
            choose_single: false,
            auto_hide: true,
            fillups: String::new(),
            stops: String::new(),
            list_type: 0,
            order: 0,
            style: 33,
            options: 0,
            drop_rest_of_word: false,
            type_separator: '?',
            max_width: 0,
            max_height: 5,
            image_scale: 100,
            multi: 0,
            case_insensitive_behaviour: 0,
            images: std::collections::BTreeMap::new(),
        }
    }
}

/// Upstream `Ordering` (`SC_ORDER_*`).
pub const ORDER_PRESORTED: i32 = 0;
pub const ORDER_CUSTOM: i32 = 1;
pub const ORDER_PERFORMSORT: i32 = 2;

/// `SC_CASEINSENSITIVEBEHAVIOUR_RESPECTCASE`.
pub const CASE_BEHAVIOUR_RESPECT_CASE: i32 = 1;

impl AutoComplete {
    /// Upstream `AutoComplete::SetList` + `Show`: splits the list on
    /// the separator (dropping empty items), sorts when
    /// `SCI_AUTOCSETORDER` is `SC_ORDER_PERFORMSORT` (case-aware,
    /// shorter items first on ties — upstream `Sorter`), and
    /// activates. `SC_ORDER_CUSTOM` and `SC_ORDER_PRESORTED` keep the
    /// given order.
    pub fn show(&mut self, len_entered: usize, caret: usize, list: &str) {
        self.list = list
            .split(self.separator)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if self.order == ORDER_PERFORMSORT && self.list.len() > 1 {
            if self.ignore_case {
                self.list.sort_by(|a, b| {
                    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
                    la.cmp(&lb).then_with(|| a.len().cmp(&b.len()))
                });
            } else {
                self.list
                    .sort_by(|a, b| a.cmp(b).then_with(|| a.len().cmp(&b.len())));
            }
        }
        self.current = 0;
        self.pos_start = caret.saturating_sub(len_entered);
        self.active = !self.list.is_empty();
    }

    /// Deactivates and returns a cancelled notification when one was shown.
    pub fn cancel(&mut self) -> Option<AutoCNotification> {
        if self.active {
            self.active = false;
            Some(AutoCNotification {
                code: crate::notification::autoc_codes::AUTOCCANCELLED,
                text: String::new(),
                position: self.pos_start,
                list_type: self.list_type,
            })
        } else {
            None
        }
    }

    /// Upstream `AutoCSelect`: selects the first item matching the prefix.
    /// Returns the matched index.
    /// Upstream `AutoComplete::Select`: binary-search the (sorted)
    /// list for the first item matching `prefix` under the case rules,
    /// select it, and honour `autoHide` — no match cancels the list
    /// (`SCI_AUTOCCANCELLED` notification) instead of keeping a stale
    /// selection. Returns the selected index, or None when the list
    /// was cancelled or nothing matched.
    pub fn select(&mut self, prefix: &str) -> Option<usize> {
        if !self.active {
            return None;
        }
        let ignore_case = self.ignore_case;
        let respect_case =
            ignore_case && self.case_insensitive_behaviour == CASE_BEHAVIOUR_RESPECT_CASE;
        let matches = |item: &str| -> bool {
            if item.len() < prefix.len() {
                return false;
            }
            let (a, b) = if ignore_case {
                (item[..prefix.len()].to_lowercase(), prefix.to_lowercase())
            } else {
                (item[..prefix.len()].to_owned(), prefix.to_owned())
            };
            a == b
        };
        // First match under the case rules.
        let location = self.list.iter().position(|item| matches(item));
        match location {
            None => {
                // Upstream: no match with autoHide -> Cancel; without
                // autoHide the selection clears but stays shown.
                if self.auto_hide {
                    self.active = false;
                } else {
                    self.current = usize::MAX;
                }
                None
            }
            Some(mut location) => {
                if respect_case {
                    // Prefer an exact-case match within the run of
                    // case-insensitive matches (upstream walks forward).
                    if let Some(exact) = self.list[location..]
                        .iter()
                        .position(|item| matches(item) && item[..prefix.len()] == *prefix)
                        .map(|i| i + location)
                    {
                        location = exact;
                    }
                }
                self.current = location;
                Some(location)
            }
        }
    }

    /// Upstream `AutoComplete::Move`: move the selection by `delta`,
    /// clamped to the list bounds.
    pub fn move_current(&mut self, delta: isize) {
        if self.list.is_empty() {
            return;
        }
        let base = self.current.min(self.list.len() - 1) as isize;
        let next = (base + delta).clamp(0, self.list.len() as isize - 1);
        self.current = next as usize;
    }

    /// The currently selected item's text.
    pub fn current_text(&self) -> Option<&str> {
        self.list.get(self.current).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_splits_on_separator_and_sets_pos_start() {
        let mut ac = AutoComplete {
            separator: ' ',
            ..AutoComplete::default()
        };
        ac.show(3, 10, "alpha beta gamma");
        assert!(ac.active);
        assert_eq!(ac.list, vec!["alpha", "beta", "gamma"]);
        assert_eq!(ac.pos_start, 7);
        assert_eq!(ac.current_text(), Some("alpha"));
    }

    #[test]
    fn select_matches_prefix_case_insensitively() {
        let mut ac = AutoComplete {
            separator: ' ',
            ignore_case: true,
            ..AutoComplete::default()
        };
        ac.show(0, 0, "alpha Beta gamma");
        assert_eq!(ac.select("be"), Some(1));
        assert_eq!(ac.current_text(), Some("Beta"));
        assert_eq!(ac.select("zz"), None);
    }
}
