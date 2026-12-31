const MOST_PERFORMED: usize = 40;
const MOST_FAILED_IN_A_ROW: usize = 5;
const MOST_UNUSABLE_IN_A_ROW: usize = 3;

#[derive(Default)]
pub struct Limits {
    performed: usize,
    failed_in_a_row: usize,
    unusable_in_a_row: usize,
}

impl Limits {
    pub fn count_action(&mut self, worked: bool) {
        if worked {
            self.performed += 1;
            self.failed_in_a_row = 0;
        } else {
            self.failed_in_a_row += 1;
        }
    }

    pub fn count_reply(&mut self, usable: bool) {
        if usable {
            self.unusable_in_a_row = 0;
        } else {
            self.unusable_in_a_row += 1;
        }
    }

    pub fn reached(&self) -> Option<String> {
        if self.performed >= MOST_PERFORMED {
            Some(format!("{MOST_PERFORMED} Recovery actions were performed"))
        } else if self.failed_in_a_row >= MOST_FAILED_IN_A_ROW {
            Some(format!(
                "{MOST_FAILED_IN_A_ROW} Recovery actions in a row failed"
            ))
        } else if self.unusable_in_a_row >= MOST_UNUSABLE_IN_A_ROW {
            Some(format!(
                "{MOST_UNUSABLE_IN_A_ROW} replies in a row could not be used"
            ))
        } else {
            None
        }
    }
}
