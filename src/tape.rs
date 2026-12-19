//! The data tape: a growable byte vector plus a pointer.

use crate::Error;

/// A tape of 8-bit cells with a movable pointer.
#[derive(Debug, Clone)]
pub struct Tape {
    cells: Vec<u8>,
    ptr: usize,
}

impl Tape {
    pub fn new(size: usize) -> Self {
        Tape {
            cells: vec![0; size.max(1)],
            ptr: 0,
        }
    }

    /// Current cell value.
    pub fn get(&self) -> u8 {
        self.cells[self.ptr]
    }

    /// Overwrite the current cell.
    pub fn set(&mut self, value: u8) {
        self.cells[self.ptr] = value;
    }

    /// Add `delta` to the current cell, wrapping at 8 bits.
    pub fn add(&mut self, delta: i32) {
        let cell = &mut self.cells[self.ptr];
        *cell = cell.wrapping_add(delta as u8);
    }

    /// Move the pointer, growing the tape to the right when needed.
    pub fn move_ptr(&mut self, delta: isize) -> Result<(), Error> {
        let target = self.ptr as isize + delta;
        if target < 0 {
            return Err(Error::PointerUnderflow);
        }
        let target = target as usize;
        if target >= self.cells.len() {
            self.cells.resize(target + 1, 0);
        }
        self.ptr = target;
        Ok(())
    }

    /// Jump the pointer to an absolute index, growing the tape to the right
    /// when needed. Used by `ind`, which takes its target from a register and
    /// so can never be negative.
    pub fn jump_to(&mut self, target: usize) {
        if target >= self.cells.len() {
            self.cells.resize(target + 1, 0);
        }
        self.ptr = target;
    }

    /// Pointer position.
    pub fn ptr(&self) -> usize {
        self.ptr
    }

    /// Number of allocated cells.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// True when no cells are allocated (never the case in practice).
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Read-only view of the whole tape.
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_wrap_at_eight_bits() {
        let mut tape = Tape::new(4);
        tape.add(255);
        assert_eq!(tape.get(), 255);
        tape.add(1);
        assert_eq!(tape.get(), 0);
        tape.add(-1);
        assert_eq!(tape.get(), 255);
    }

    #[test]
    fn tape_grows_to_the_right() {
        let mut tape = Tape::new(1);
        tape.move_ptr(9).unwrap();
        assert_eq!(tape.ptr(), 9);
        assert!(tape.len() >= 10);
        tape.set(7);
        assert_eq!(tape.get(), 7);
    }

    #[test]
    fn jump_to_grows_the_tape() {
        let mut tape = Tape::new(1);
        tape.jump_to(200);
        assert_eq!(tape.ptr(), 200);
        assert!(tape.len() >= 201);
        tape.set(9);
        assert_eq!(tape.get(), 9);
        // Jumping backwards never shrinks the tape.
        tape.jump_to(3);
        assert_eq!(tape.ptr(), 3);
        assert!(tape.len() >= 201);
    }

    #[test]
    fn moving_left_of_zero_fails() {
        let mut tape = Tape::new(4);
        assert!(matches!(
            tape.move_ptr(-1),
            Err(Error::PointerUnderflow)
        ));
    }
}
