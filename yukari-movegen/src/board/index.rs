use std::{
    convert::TryFrom,
    num::NonZeroU8,
    ops::{BitAnd, Index, IndexMut},
    simd::{cmp::SimdPartialEq, mask8x64, num::SimdUint, u32x64, u64x8, u8x64, LaneCount, Simd, SupportedLaneCount},
};

use crate::{
    Piece,
    board::{bitlist::BitlistArray, piecemask::Piecemask},
    colour::Colour,
    square::Square,
};

#[allow(clippy::module_name_repetitions)]
#[derive(Copy, Clone, Debug, Ord, PartialOrd, Eq, PartialEq)]
#[repr(transparent)]
pub struct PieceIndex(NonZeroU8);

impl PieceIndex {
    /// # Safety
    /// `x` must be in the range 0-31.
    #[must_use]
    pub const unsafe fn new_unchecked(x: u8) -> Self {
        Self(unsafe { NonZeroU8::new_unchecked(x + 1) })
    }

    #[must_use]
    pub const fn into_inner(self) -> u8 {
        (self.0.get() - 1) & 31
    }

    #[must_use]
    pub const fn is_white(self) -> bool {
        self.into_inner() <= 15
    }

    #[must_use]
    pub const fn is_black(self) -> bool {
        self.into_inner() >= 16
    }

    #[must_use]
    pub const fn colour(self) -> Colour {
        if self.is_white() { Colour::White } else { Colour::Black }
    }
}

impl TryFrom<u8> for PieceIndex {
    type Error = ();

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        if value > 31 {
            return Err(());
        }

        // SAFETY: value + 1 is always non-zero.
        Ok(Self(unsafe { NonZeroU8::new_unchecked(value + 1) }))
    }
}

impl From<PieceIndex> for Colour {
    fn from(index: PieceIndex) -> Self {
        if index.is_white() { Self::White } else { Self::Black }
    }
}

/// A `Square` -> `PieceIndex` mapping.
#[derive(Clone)]
#[repr(transparent)]
pub struct PieceIndexArray([Option<PieceIndex>; 64]);

impl PieceIndexArray {
    /// Create a new `PieceIndexArray`.
    pub const fn new() -> Self {
        Self([None; 64])
    }

    /// Add a `PieceIndex` to a `Square`. Panics if the square is occupied.
    pub fn add_piece(&mut self, piece_index: PieceIndex, square: Square) {
        debug_assert!(self[square].is_none(), "attempted to add piece to occupied square");
        self[square] = Some(piece_index);
    }

    /// Remove a `PieceIndex` from a `Square`. Panics if the square is empty or contains a different `PieceIndex`.
    pub fn remove_piece(&mut self, _piece_index: PieceIndex, square: Square) {
        self[square] = None;
        /*match self[square] {
            None => panic!("attempted to remove piece from empty square"),
            Some(square_index) => {
                debug_assert!(
                    square_index == piece_index,
                    "attempted to remove wrong piece from square"
                );
                self[square] = None;
            }
        }*/
    }

    /// Move a piece from `from_square` to `dest_square`
    pub fn move_piece(&mut self, piece_index: PieceIndex, from_square: Square, dest_square: Square) {
        self[from_square] = None;
        self[dest_square] = Some(piece_index);
    }

    /// Remap the array into ray-space for `square`.
    // works
    pub fn to_rays(&self, square: Square) -> PieceIndexRays {
        let this = unsafe { std::mem::transmute::<[Option<PieceIndex>; 64], u8x64>(self.0) };
        let perm = square.ray_perm();
        let perm = unsafe { std::mem::transmute::<[Option<Square>; 64], u8x64>(*perm) };
        PieceIndexRays(swizzle_dyn(this, perm - u8x64::splat(1)))
    }

    pub fn to_bitlist_array(&self) -> BitlistArray {
        let this = unsafe { std::mem::transmute::<[Option<PieceIndex>; 64], u8x64>(self.0) };
        let valid = this.simd_ne(u8x64::splat(0)).cast::<i32>();
        let valid = valid.select(u32x64::splat(1), u32x64::splat(0));
        let this = (this - u8x64::splat(1)).cast::<u32>();
        BitlistArray::from(valid << this)
    }

    pub fn occupied(&self) -> RayMask {
        let this = unsafe { std::mem::transmute::<[Option<PieceIndex>; 64], u8x64>(self.0) };
        RayMask(this.simd_ne(u8x64::splat(0)))
    }
}

impl Index<Square> for PieceIndexArray {
    type Output = Option<PieceIndex>;

    fn index(&self, index: Square) -> &Self::Output {
        &self.0[usize::from(index.into_inner())]
    }
}

impl IndexMut<Square> for PieceIndexArray {
    fn index_mut(&mut self, index: Square) -> &mut Self::Output {
        &mut self.0[usize::from(index.into_inner())]
    }
}

/// A `Square` -> `PieceIndex` mapping in ray-space.
#[derive(Clone)]
#[repr(transparent)]
pub struct PieceIndexRays(u8x64);

impl Index<Square> for PieceIndexRays {
    type Output = Option<PieceIndex>;

    fn index(&self, index: Square) -> &Self::Output {
        let x = &self.0[usize::from(index.into_inner())];
        unsafe { &*std::ptr::from_ref(x).cast() }
    }
}

impl IndexMut<Square> for PieceIndexRays {
    fn index_mut(&mut self, index: Square) -> &mut Self::Output {
        let x = &mut self.0[usize::from(index.into_inner())];
        unsafe { &mut *std::ptr::from_mut(x).cast() }
    }
}

const HORSE: u8 = 0b000_0100;
const ORTH: u8 = 0b011_0000;
const DIAG: u8 = 0b010_1000;
const ORTH_NEAR: u8 = 0b111_0000;
const WPAWN_NEAR: u8 = 0b110_1001;
const BPAWN_NEAR: u8 = 0b110_1010;

static ATTACKER_LUT: [u8; 64] = [
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // N
    HORSE, BPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // NE
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // E
    HORSE, WPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // SE
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // S
    HORSE, WPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // SW
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // W
    HORSE, BPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // NW
];

static ATTACK_LUT: [u8; 64] = [
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // N
    HORSE, WPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // NE
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // E
    HORSE, BPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // SE
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // S
    HORSE, BPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // SW
    HORSE, ORTH_NEAR, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // W
    HORSE, WPAWN_NEAR, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // NW
];

static SLIDER_LUT: [u8; 64] = [
    0, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // N
    0, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // NE
    0, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // E
    0, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // SE
    0, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // S
    0, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // SW
    0, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, ORTH, // W
    0, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, DIAG, // NW
];

const NONE: u8 = unsafe { std::mem::transmute::<Option<Piece>, u8>(None) };
const B: u8 = unsafe { std::mem::transmute::<Option<Piece>, u8>(Some(Piece::Bishop)) };
const R: u8 = unsafe { std::mem::transmute::<Option<Piece>, u8>(Some(Piece::Rook)) };
const Q: u8 = unsafe { std::mem::transmute::<Option<Piece>, u8>(Some(Piece::Queen)) };

static ROOK_BISHOP_MASK: [u8; 64] = [
    NONE, R, R, R, R, R, R, R,  // N
    NONE, B, B, B, B, B, B, B,  // NE
    NONE, R, R, R, R, R, R, R,  // E
    NONE, B, B, B, B, B, B, B,  // SE
    NONE, R, R, R, R, R, R, R,  // S
    NONE, B, B, B, B, B, B, B,  // SW
    NONE, R, R, R, R, R, R, R,  // W
    NONE, B, B, B, B, B, B, B,  // NW
];

static QUEEN_MASK: [u8; 64] = [
    NONE, Q, Q, Q, Q, Q, Q, Q,  // N
    NONE, Q, Q, Q, Q, Q, Q, Q,  // NE
    NONE, Q, Q, Q, Q, Q, Q, Q,  // E
    NONE, Q, Q, Q, Q, Q, Q, Q,  // SE
    NONE, Q, Q, Q, Q, Q, Q, Q,  // S
    NONE, Q, Q, Q, Q, Q, Q, Q,  // SW
    NONE, Q, Q, Q, Q, Q, Q, Q,  // W
    NONE, Q, Q, Q, Q, Q, Q, Q,  // NW
];

fn piece_to_lutbit(colour: Colour, piece: Piece) -> u8 {
    let piece = piece as usize + if piece == Piece::Pawn { colour as usize } else { 1 };
    u8::from(1 << piece)
}

// Implementation adapted from portable_simd
#[allow(dead_code)]
#[inline(always)]
unsafe fn transize<T, const N: usize>(
    f: unsafe fn(T, T) -> T,
    a: Simd<u8, N>,
    b: Simd<u8, N>,
) -> Simd<u8, N>
where
    LaneCount<N>: SupportedLaneCount,
{
    // SAFETY: Same obligation to use this function as to use mem::transmute_copy.
    unsafe { std::mem::transmute_copy(&f(std::mem::transmute_copy(&a), std::mem::transmute_copy(&b))) }
}

// Implementation adapted from portable_simd
#[inline]
pub fn swizzle_dyn(input: Simd<u8, 64>, idxs: Simd<u8, 64>) -> Simd<u8, 64> {
    #![allow(unused_imports, unused_unsafe)]
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64 as x86;
    unsafe {
        match true {
            #[cfg(all(target_feature = "avx512vl", target_feature = "avx512vbmi"))]
            _ => {
                let swizzler = |bytes, idxs| {
                    let mask = x86::_mm512_cmp_epu8_mask::<{ x86::_MM_CMPINT_LT }>(
                        idxs,
                        Simd::<u8, 64>::splat(64).into(),
                    );
                    x86::_mm512_maskz_permutexvar_epi8(mask, idxs, bytes)
                };
                transize(swizzler, input, idxs)
            },
            #[cfg(all(target_feature = "avx2", not(target_feature = "avx512vbmi")))]
            _ => {
                let swizzler = |bytes: Simd<u8, 64>, idxs: Simd<u8, 64>| {
                    let half_swizzler = |bytes0: Simd<u8, 32>, bytes1: Simd<u8, 32>, idxs: Simd<u8, 32>| {
                        let mask0 = idxs << 2;
                        let mask1 = idxs << 3;

                        let lolo0 = x86::_mm256_permute2x128_si256::<0x00>(bytes0.into(), bytes0.into());
                        let hihi0 = x86::_mm256_permute2x128_si256::<0x11>(bytes0.into(), bytes0.into());
                        let x0 = x86::_mm256_shuffle_epi8(lolo0, idxs.into());
                        let x1 = x86::_mm256_shuffle_epi8(hihi0, idxs.into());
                        let x = x86::_mm256_blendv_epi8(x0, x1, mask1.into());

                        let lolo1 = x86::_mm256_permute2x128_si256::<0x00>(bytes1.into(), bytes1.into());
                        let hihi1 = x86::_mm256_permute2x128_si256::<0x11>(bytes1.into(), bytes1.into());
                        let y0 = x86::_mm256_shuffle_epi8(lolo1, idxs.into());
                        let y1 = x86::_mm256_shuffle_epi8(hihi1, idxs.into());
                        let y = x86::_mm256_blendv_epi8(y0, y1, mask1.into());

                        x86::_mm256_blendv_epi8(x, y, mask0.into())
                    };

                    let bytes0 = bytes.extract::<0, 32>();
                    let bytes1 = bytes.extract::<32, 32>();
                    let idxs0 = idxs.extract::<0, 32>();
                    let idxs1 = idxs.extract::<32, 32>();

                    let z0 = half_swizzler(bytes0, bytes1, idxs0);
                    let z1 = half_swizzler(bytes0, bytes1, idxs1);

                    unsafe {
                        use std::simd::u8x32;
                        std::mem::transmute::<[u8x32; 2], u8x64>([z0.into(), z1.into()])
                    }
                };
                transize(swizzler, input, idxs)
            }
            _ => {
                input.swizzle_dyn(idxs)
            }
        }
    }
}

impl PieceIndexRays {
    pub fn attacks_from(index: PieceIndex, piece: Piece) -> Self {
        let attack_lut = unsafe { std::mem::transmute::<[u8; 64], u8x64>(ATTACK_LUT) };
        let mask = (attack_lut & u8x64::splat(piece_to_lutbit(index.colour(), piece))).simd_ne(u8x64::splat(0));
        Self(mask.select(u8x64::splat(index.into_inner() + 1), u8x64::splat(0)))
    }

    // works
    pub fn to_piece_rays(&self, piecemasks: &Piecemask) -> PieceRays {
        let pieces = piecemasks.into_inner().resize::<64>(6);
        PieceRays(swizzle_dyn(pieces, self.0 - u8x64::splat(1)))
    }

    // no current simd impl
    pub fn attackers(&self, piecemasks: &Piecemask) -> RayMask {
        let mut mask = RayMask(mask8x64::splat(false));
        for square in 0..64 {
            let sq = unsafe { Square::from_u8_unchecked(square) };
            let Some(index) = self[sq] else { continue };
            let Some(piece) = piecemasks.piece(index) else { unreachable!() };
            let valid = (ATTACKER_LUT[square as usize] & piece_to_lutbit(index.colour(), piece)) != 0;
            mask.0.set(square as usize, valid);
        }
        mask
    }

    // works
    pub fn sliders(&self, piecemasks: &Piecemask) -> RayMask {
        let piece_rays = self.to_piece_rays(piecemasks);
        let rook_bishop_mask = u8x64::from_array(ROOK_BISHOP_MASK);
        let queen_mask = u8x64::from_array(QUEEN_MASK);
        RayMask(piece_rays.0.simd_eq(rook_bishop_mask) | piece_rays.0.simd_eq(queen_mask))
    }

    // works
    pub fn occupied(&self) -> RayMask {
        RayMask(self.0.simd_ne(u8x64::splat(0)))
    }

    // unused, so can't verify correctness
    pub fn pieces_of_colour(&self, colour: Colour) -> RayMask {
        let mut mask = RayMask(mask8x64::splat(false));
        for square in 0..64 {
            let sq = unsafe { Square::from_u8_unchecked(square) };
            if let Some(index) = self[sq]
                && index.colour() == colour
            {
                mask.0.set(square as usize, true);
            }
        }
        mask
    }

    // works; "basically optimal" - lily
    pub fn mask(&mut self, mask: RayMask) {
        self.0 = mask.0.select(self.0, u8x64::splat(0));
    }

    // works
    pub fn ray_broadcast(&mut self) {
        #![allow(unused_imports, unused_unsafe)]
        #[cfg(target_arch = "x86_64")]
        use core::arch::x86_64 as x86;
        match true {
            #[cfg(target_feature = "avx2")]
            _ => {
                use std::simd::u8x32;

                let this0 = self.0.extract::<0, 32>();
                let this1 = self.0.extract::<32, 32>();

                let half = |x: Simd<u8, 32>| {
                    let x = unsafe { x86::_mm256_sad_epu8(x.into(), x86::_mm256_setzero_si256()) };
                    let idxs = u8x32::from_array([
                        0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                        0xFF, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08,
                        0xFF, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
                        0xFF, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18,
                    ]);
                    unsafe { x86::_mm256_shuffle_epi8(x, idxs.into()) }
                };

                let z0 = half(this0);
                let z1 = half(this1);

                self.0 = unsafe { std::mem::transmute::<[u8x32; 2], u8x64>([z0.into(), z1.into()]) }
            }
            _ => {
                let mut rays = unsafe { std::mem::transmute::<[u8; 64], u64x8>(self.0.to_array()) };
                rays *= u64x8::splat(0x0101_0101_0101_0101);
                rays >>= 56;
                rays *= u64x8::splat(0x0101_0101_0101_0101);
                self.0 = unsafe { std::mem::transmute::<u64x8, u8x64>(rays) };
            }
        }
    }

    // works
    pub fn rotate_180(&mut self) {
        self.0 = self.0.rotate_elements_left::<32>();
    }

    // works
    pub fn to_mailbox(&self, square: Square) -> PieceIndexArray {
        let bperm = square.ray_bperm();
        let bperm = unsafe { std::mem::transmute::<[Option<Square>; 64], u8x64>(*bperm) };
        let result = swizzle_dyn(self.0, bperm - u8x64::splat(1));
        PieceIndexArray(unsafe { std::mem::transmute::<u8x64, [Option<PieceIndex>; 64]>(result) })
    }
}

/// A `Square` -> `Piece` mapping in ray-space.
#[derive(Clone)]
#[repr(transparent)]
pub struct PieceRays(u8x64);

impl Index<Square> for PieceRays {
    type Output = Option<Piece>;

    fn index(&self, index: Square) -> &Self::Output {
        let x = &self.0[usize::from(index.into_inner())];
        unsafe { &*std::ptr::from_ref(x).cast() }
    }
}

impl IndexMut<Square> for PieceRays {
    fn index_mut(&mut self, index: Square) -> &mut Self::Output {
        let x = &mut self.0[usize::from(index.into_inner())];
        unsafe { &mut *std::ptr::from_mut(x).cast() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub struct RayMask(mask8x64);

impl BitAnd for RayMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl From<mask8x64> for RayMask {
    fn from(value: mask8x64) -> Self {
        Self(value)
    }
}

impl RayMask {
    pub fn mask_to_nearest(self) -> Self {
        let o = self.0 | mask8x64::from_bitmask(0x8181_8181_8181_8181);
        Self(o ^ mask8x64::from_bitmask(o.to_bitmask() - 0x0303_0303_0303_0303))
    }

    pub fn without_knights(self) -> Self {
        Self(self.0 & mask8x64::from_bitmask(0xfefe_fefe_fefe_fefe))
    }

    pub fn nearest(self) -> Self {
        Self(self.0 & self.mask_to_nearest().0)
    }

    pub fn nth(self, index: usize) -> bool {
        self.0.test(index)
    }

    pub fn into_inner(self) -> u64 {
        self.0.to_bitmask()
    }
}
