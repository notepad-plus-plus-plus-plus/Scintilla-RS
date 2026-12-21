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

impl AutoComplete {
    /// Upstream `AutoCompletion::Show`: splits the list and activates.
    pub fn show(&mut self, len_entered: usize, caret: usize, list: &str) {
        self.list = list
            .split(self.separator)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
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
    pub fn select(&mut self, prefix: &str) -> Option<usize> {
        let needle = if self.ignore_case {
            prefix.to_lowercase()
        } else {
            prefix.to_owned()
        };
        let index = self.list.iter().position(|item| {
            let candidate = if self.ignore_case {
                item.to_lowercase()
            } else {
                item.clone()
            };
            candidate.starts_with(&needle)
        })?;
        self.current = index;
        Some(index)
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
