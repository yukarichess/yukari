use std::simd::{cmp::SimdPartialEq, u8x32};

use super::{bitlist::Bitlist, index::PieceIndex};
use crate::{colour::Colour, piece::Piece};

#[derive(Clone)]
#[repr(transparent)]
pub struct Piecemask(u8x32);

// I would never assume the internal representation of a type.
const PIECE_NONE: u8 = unsafe { std::mem::transmute::<Option<Piece>, u8>(None) };

impl Default for Piecemask {
    fn default() -> Self {
        Self::new()
    }
}

impl Piecemask {
    pub const fn new() -> Self {
        Self(u8x32::splat(PIECE_NONE))
    }

    pub fn empty(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(PIECE_NONE)).to_bitmask() as u32).into()
    }

    pub fn occupied(&self) -> Bitlist {
        (self.0.simd_ne(u8x32::splat(PIECE_NONE)).to_bitmask() as u32).into()
    }

    /// Return a bitlist of all pawns.
    pub fn pawns(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(0)).to_bitmask() as u32).into()
    }

    /// Return a bitlist of all knights.
    pub fn knights(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(1)).to_bitmask() as u32).into()
    }

    /// Return a bitlist of all bishops.
    pub fn bishops(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(2)).to_bitmask() as u32).into()
    }

    /// Return a bitlist of all rooks.
    pub fn rooks(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(3)).to_bitmask() as u32).into()
    }

    /// Return a bitlist of all queens.
    pub fn queens(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(4)).to_bitmask() as u32).into()
    }

    /// Return a bitlist of all kings.
    pub fn kings(&self) -> Bitlist {
        (self.0.simd_eq(u8x32::splat(5)).to_bitmask() as u32).into()
    }

    pub fn white(&self) -> Bitlist {
        self.occupied().and(Bitlist::white())
    }

    pub fn black(&self) -> Bitlist {
        self.occupied().and(Bitlist::black())
    }

    pub fn pieces_of_colour(&self, colour: Colour) -> Bitlist {
        match colour {
            Colour::White => self.white(),
            Colour::Black => self.black(),
        }
    }

    pub fn piece(&self, index: PieceIndex) -> Option<Piece> {
        let x = self.0[index.into_inner() as usize];
        unsafe { std::mem::transmute::<u8, Option<Piece>>(x) }
    }

    /// Add a piece to a `Piecemask`.
    ///
    /// Panics if adding a piece would give `colour` more than 16 pieces.
    pub fn add_piece(&mut self, piece: Piece, colour: Colour) -> PieceIndex {
        // SAFETY: a standard chess board has 32 pieces, of which 16 are white and 16 are black.
        // Here we have a 32-bit integer, of which 16 bits are white and 16 are black.
        // Thus, any position where one side has more than 16 pieces is by the rules of chess impossible to reach,
        // and thus every time this gets called there will be at least one empty bit.
        let piece_index = unsafe { (self.empty() & Bitlist::mask_from_colour(colour)).peek_nonzero() };
        self.0[piece_index.into_inner() as usize] = piece as usize as u8;

        piece_index
    }

    /// Remove a piece from a Piecemask.
    ///
    /// Panics if `piece_index` is not a valid piece.
    pub fn remove_piece(&mut self, index: PieceIndex) {
        self.0[index.into_inner() as usize] = PIECE_NONE;
    }

    pub fn into_inner(&self) -> u8x32 {
        self.0
    }
}
