use std::cell::Cell;

use crate::errors::FormatError;

pub struct Budget {
    left: Cell<usize>,
    refusal: &'static str,
}

impl Budget {
    pub fn new(limit: usize, refusal: &'static str) -> Self {
        Self { left: Cell::new(limit), refusal }
    }

    pub fn spend(&self, amount: usize) -> Result<(), FormatError> {
        let left = self.left.get().checked_sub(amount).ok_or_else(|| FormatError::new(self.refusal))?;
        self.left.set(left);
        Ok(())
    }
}
