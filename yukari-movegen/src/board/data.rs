use super::{
    bitlist::{Bitlist, BitlistArray},
    eval::Eval,
    index::{PieceIndex, PieceIndexArray},
    piecelist::Piecelist,
    piecemask::Piecemask,
    zobrist::Zobrist,
};
use crate::{
    board::index::{PieceIndexRays, RayMask}, colour::Colour, piece::Piece, square::{Direction, Square}, File
};

#[allow(clippy::module_name_repetitions)]
#[derive(Clone)]
pub struct BoardData {
    bitlist: BitlistArray,
    piecelist: Piecelist,
    index: PieceIndexArray,
    piecemask: Piecemask,
    /// Zobrist hash.
    hash: u64,
    /// Evaluation state.
    eval: Eval,
}

impl Default for BoardData {
    fn default() -> Self {
        Self::new()
    }
}

impl BoardData {
    /// Create a new board.
    pub fn new() -> Self {
        Self {
            bitlist: BitlistArray::new(),
            piecelist: Piecelist::new(),
            index: PieceIndexArray::new(),
            piecemask: Piecemask::new(),
            hash: 0,
            eval: Eval::new(),
        }
    }

    /// Borrow the internal attack table.
    pub const fn attacks(&self) -> &BitlistArray {
        &self.bitlist
    }

    /// Borrow the internal piece mask.
    pub const fn piecemask(&self) -> &Piecemask {
        &self.piecemask
    }

    /// Return the piece index on a square, if any.
    pub fn piece_index(&self, square: Square) -> Option<PieceIndex> {
        self.index[square]
    }

    /// Return the attacks to a square by a colour.
    pub fn attacks_to(&self, square: Square, colour: Colour) -> Bitlist {
        self.bitlist[square] & Bitlist::mask_from_colour(colour)
    }

    /// Return the square a piece resides on.
    pub fn square_of_piece(&self, bit: PieceIndex) -> Square {
        self.piecelist.get(bit)
    }

    /// True if the square has a piece on it.
    pub fn has_piece(&self, square: Square) -> bool {
        self.index[square].is_some()
    }

    /// Return the square of the king of a given colour.
    pub fn king_square(&self, colour: Colour) -> Square {
        let king_index = unsafe { (self.piecemask.kings() & Bitlist::mask_from_colour(colour)).peek_nonzero() };
        self.square_of_piece(king_index)
    }

    /// Given a piece index, return its piece type.
    pub fn piece_from_bit(&self, bit: PieceIndex) -> Piece {
        self.piecemask.piece(bit).map_or_else(|| {
            panic!("piece index corresponds to invalid piece");
        }, |piece| piece)
    }

    /// Given a square, return the piece type of it, if any.
    pub fn piece_from_square(&self, square: Square) -> Option<Piece> {
        self.piecemask.piece(self.index[square]?)
    }

    /// Given a square, return the colour of the piece on it, if any.
    pub fn colour_from_square(&self, square: Square) -> Option<Colour> {
        Some(Colour::from(self.index[square]?))
    }

    /// Zobrist hash of this position.
    pub const fn hash(&self) -> u64 {
        self.hash
    }

    /// Pawn-only Zobrist hash of this position.
    pub fn hash_pawns(&self) -> u64 {
        let mut hash = 0;
        for pawn in self.piecemask.pawns() {
            let square = self.square_of_piece(pawn);
            let colour = pawn.colour();
            Zobrist::add_piece(colour, Piece::Pawn, square, &mut hash);
        }
        hash
    }

    /// Add a `Piece` to a `Square`.
    pub fn add_piece(&mut self, piece: Piece, colour: Colour, square: Square, update: bool) {
        let piece_index = self.piecemask.add_piece(piece, colour);
        self.piecelist.add_piece(piece_index, square);
        self.index.add_piece(piece_index, square);
        Zobrist::add_piece(colour, self.piece_from_bit(piece_index), square, &mut self.hash);

        if update {
            let white_king = self.king_square(Colour::White);
            let black_king = self.king_square(Colour::Black);
            self.eval.add_piece(piece, square, colour, white_king, black_king);

            self.update_attacks(square, piece_index, piece, true);
            self.update_sliders(square, false);
            // fixup: add threats to new square
            for attack in self.bitlist[square] & !Bitlist::from_piece(piece_index) {
                self.eval.add_threat(
                    self.piece_from_bit(attack),
                    self.square_of_piece(attack),
                    square,
                    attack.colour(),
                    Some(piece_index.colour()),
                    white_king,
                    black_king,
                );
            }
        }
    }

    /// Remove a piece from a square.
    pub fn remove_piece(&mut self, piece_index: PieceIndex, update: bool) {
        let square = self.square_of_piece(piece_index);
        let piece = self.piece_from_bit(piece_index);
        self.piecemask.remove_piece(piece_index);
        self.piecelist.remove_piece(piece_index, square);
        self.index.remove_piece(piece_index, square);
        Zobrist::remove_piece(piece_index.colour(), piece, square, &mut self.hash);

        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);
        self.eval.remove_piece(piece, square, piece_index.colour(), white_king, black_king);

        if update {
            self.update_attacks(square, piece_index, piece, false);
            self.update_sliders(square, true);
            // fixup: clear threats to old square
            for attack in self.bitlist[square] & !Bitlist::from_piece(piece_index) {
                self.eval.remove_threat(
                    self.piece_from_bit(attack),
                    self.square_of_piece(attack),
                    square,
                    attack.colour(),
                    Some(piece_index.colour()),
                    white_king,
                    black_king,
                );
            }
        }
    }

    pub fn rebuild_accumulators(&mut self) {
        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);
        //println!("===");
        self.eval = Eval::new();
        for square in 0..64 {
            let square = unsafe { Square::from_u8_unchecked(square) };
            let Some(square_piece_index) = self.index[square] else { continue };

            for attack in self.bitlist[square] {
                self.eval.add_threat(
                    self.piece_from_bit(attack),
                    self.square_of_piece(attack),
                    square,
                    attack.colour(),
                    self.colour_from_square(square),
                    white_king,
                    black_king,
                );
            }

            self.eval.add_piece(
                self.piece_from_bit(square_piece_index),
                square,
                square_piece_index.colour(),
                white_king,
                black_king,
            );
        }
    }

    fn move_piece_rebuild_accumulator(&mut self, from_square: Square, to_square: Square) {
        let piece_index = self.index[to_square].expect("attempted to move piece from empty square");
        let piece = self.piece_from_bit(piece_index);

        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);

        // we need to rebuild the accumulator ;~;
        self.eval.reset_colour(piece_index.colour());
        for square in 0..64 {
            let square = unsafe { Square::from_u8_unchecked(square) };
            let Some(square_piece_index) = self.index[square] else { continue };

            for attack in self.bitlist[square] {
                self.eval.add_threat_for_acc(
                    self.piece_from_bit(attack),
                    self.square_of_piece(attack),
                    square,
                    attack.colour(),
                    self.colour_from_square(square),
                    white_king,
                    black_king,
                    piece_index.is_white(),
                );
            }
            self.eval.add_piece_for_acc(
                self.piece_from_bit(square_piece_index),
                square,
                square_piece_index.colour(),
                white_king,
                black_king,
                piece_index.is_white(),
            );
        }

        self.eval.remove_piece_for_acc(piece, from_square, piece_index.colour(), white_king, black_king, !piece_index.is_white());
        self.eval.add_piece_for_acc(piece, to_square, piece_index.colour(), white_king, black_king, !piece_index.is_white());
        // fixup: clear threats to old square
        for attack in self.bitlist[from_square] & !Bitlist::from_piece(piece_index) {
            self.eval.remove_threat_for_acc(
                self.piece_from_bit(attack),
                self.square_of_piece(attack),
                from_square,
                attack.colour(),
                self.colour_from_square(to_square),
                white_king,
                black_king,
                !piece_index.is_white(),
            );
        }

        // fixup: add threats to new square
        for attack in self.bitlist[to_square] & !Bitlist::from_piece(piece_index) {
            self.eval.add_threat_for_acc(
                self.piece_from_bit(attack),
                self.square_of_piece(attack),
                to_square,
                attack.colour(),
                self.colour_from_square(to_square),
                white_king,
                black_king,
                !piece_index.is_white(),
            );
        }
    }

    /// Move a piece from a square to another square.
    pub fn move_piece(&mut self, from_square: Square, to_square: Square) {
        let piece_index = self.index[from_square].expect("attempted to move piece from empty square");
        let piece = self.piece_from_bit(piece_index);

        self.update_attacks(from_square, piece_index, piece, false);

        self.update_sliders_on_move(from_square, to_square);
        self.piecelist.move_piece(piece_index, to_square);
        self.index.move_piece(piece_index, from_square, to_square);
        Zobrist::move_piece(piece_index.colour(), piece, from_square, to_square, &mut self.hash);

        self.update_attacks(to_square, piece_index, piece, true);

        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);

        let from_file = File::from(from_square);
        let to_file = File::from(to_square);
        if crate::board::eval::HORIZONTAL_MIRROR
            && piece == Piece::King
            && ((from_file >= File::E && to_file <= File::D) || (from_file <= File::D && to_file >= File::E))
        {
            self.move_piece_rebuild_accumulator(from_square, to_square);
            return;
        }

        self.eval.move_piece(piece, from_square, to_square, piece_index.colour(), white_king, black_king);

        // fixup: clear threats to old square
        for attack in self.bitlist[from_square] & !Bitlist::from_piece(piece_index) {
            self.eval.remove_threat(
                self.piece_from_bit(attack),
                self.square_of_piece(attack),
                from_square,
                attack.colour(),
                self.colour_from_square(to_square),
                white_king,
                black_king,
            );
        }

        // fixup: add threats to new square
        for attack in self.bitlist[to_square] & !Bitlist::from_piece(piece_index) {
            self.eval.add_threat(
                self.piece_from_bit(attack),
                self.square_of_piece(attack),
                to_square,
                attack.colour(),
                self.colour_from_square(to_square),
                white_king,
                black_king,
            );
        }

        debug_assert!(!self.bitlist[to_square].contains(piece_index.into()), "piece on {to_square} cannot attack itself");
    }

    /// Set the en-passant square.
    pub fn set_ep(&mut self, old: Option<Square>, new: Option<Square>) {
        Zobrist::set_ep(old, new, &mut self.hash);
    }

    /// Add castling rights.
    pub fn add_castling(&mut self, kind: usize) {
        Zobrist::add_castling(kind, &mut self.hash);
    }

    /// Remove castling rights.
    pub fn remove_castling(&mut self, kind: usize) {
        Zobrist::remove_castling(kind, &mut self.hash);
    }

    /// Toggle side to move.
    pub fn toggle_side(&mut self) {
        Zobrist::toggle_side(&mut self.hash);
    }

    /// Evaluation from the perspective of `colour`.
    pub fn eval(&self, colour: Colour) -> i32 {
        self.eval.get(self.piecemask().occupied().count_ones() as usize, colour)
    }

    /// Rebuild the attack set for the board.
    pub fn rebuild_attacks(&mut self) {
        for square in 0_u8..64 {
            // SAFETY: index is always in bounds.
            let index = unsafe { Square::from_u8_unchecked(square) };
            self.bitlist.clear(index);
        }

        for square in 0_u8..64 {
            // SAFETY: square is always in bounds.
            let square = unsafe { Square::from_u8_unchecked(square) };
            if let Some(bit) = self.index[square] {
                let piece = self.piece_from_bit(bit);
                self.update_attacks(square, bit, piece, true);
            }
        }
    }

    /// Add or remove attacks for a square.
    fn update_attacks(&mut self, square: Square, bit: PieceIndex, piece: Piece, add: bool) {
        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);

        if !add {
            let occupied = self.index.occupied();
            let attacks = self.bitlist.mask_of_attacks(bit);
            let mut threats = (occupied & attacks).into_inner();
            while threats != 0 {
                let dest = threats.trailing_zeros();
                let dest = unsafe { Square::from_u8_unchecked(dest as u8) };
                threats &= threats - 1;
                self.eval.remove_threat(piece, square, dest, bit.colour(), self.index[dest].map(PieceIndex::colour), white_king, black_king);
            }
            self.bitlist.remove_all_by_piece(bit);
            return;
        }

        let update = |bitlist: &mut BitlistArray, index: &PieceIndexArray, eval: &mut Eval, dest: Square| {
            bitlist.add_piece(dest, bit);
            eval.add_threat(piece, square, dest, bit.colour(), index[dest].map(PieceIndex::colour), white_king, black_king);
        };

        let slide = |bitlist: &mut BitlistArray, eval: &mut Eval, index: &PieceIndexArray, dir: Direction| {
            let mut sq = square.travel(dir);
            while let Some(square) = sq {
                update(bitlist, index, eval, square);
                sq = square.travel(dir).filter(|_| index[square].is_none());
            }
        };

        let leap = |bitlist: &mut BitlistArray, eval: &mut Eval, index: &PieceIndexArray, dir: Direction| {
            if let Some(dest) = square.travel(dir) {
                update(bitlist, index, eval, dest);
            }
        };

        debug_assert!(
            !self.bitlist[square].contains(bit.into()),
            "{:?} on {square} cannot attack itself",
            self.piece_from_square(square)
        );

        if piece == Piece::Pawn {
            if bit.is_white() {
                leap(&mut self.bitlist, &mut self.eval, &self.index, Direction::NorthEast);
                leap(&mut self.bitlist, &mut self.eval, &self.index, Direction::NorthWest);
            } else {
                leap(&mut self.bitlist, &mut self.eval, &self.index, Direction::SouthEast);
                leap(&mut self.bitlist, &mut self.eval, &self.index, Direction::SouthWest);
            }
            return;
        }
        if piece == Piece::Knight {
            const DIRS: [Direction; 8] = [
                Direction::NorthNorthEast,
                Direction::EastNorthEast,
                Direction::EastSouthEast,
                Direction::SouthSouthEast,
                Direction::SouthSouthWest,
                Direction::WestSouthWest,
                Direction::WestNorthWest,
                Direction::NorthNorthWest,
            ];
            for dir in DIRS {
                leap(&mut self.bitlist, &mut self.eval, &self.index, dir);
            }
            return;
        }
        if piece == Piece::King {
            const DIRS: [Direction; 8] = [
                Direction::North,
                Direction::NorthEast,
                Direction::East,
                Direction::SouthEast,
                Direction::South,
                Direction::SouthWest,
                Direction::West,
                Direction::NorthWest,
            ];
            for dir in DIRS {
                leap(&mut self.bitlist, &mut self.eval, &self.index, dir);
            }
            return;
        }
        if piece == Piece::Bishop || piece == Piece::Queen {
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::NorthEast);
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::SouthEast);
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::SouthWest);
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::NorthWest);
            if piece == Piece::Bishop {
                return;
            }
        }
        if piece == Piece::Rook || piece == Piece::Queen {
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::North);
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::East);
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::South);
            slide(&mut self.bitlist, &mut self.eval, &self.index, Direction::West);
            return;
        }

        debug_assert!(
            !self.bitlist[square].contains(bit.into()),
            "{:?} on {square} cannot attack itself",
            self.piece_from_square(square)
        );
    }

    /// Extend or remove slider attacks to a square.
    fn update_sliders(&mut self, square: Square, add: bool) {
        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);
        let mut rays = self.index.to_rays(square);
        let valid_ray_extent = rays.occupied().mask_to_nearest();

        // 1. Detect all eligible sliders that can see the focus square.

        let nearest = rays.occupied().nearest();
        let sliders = rays.sliders(&self.piecemask);
        let visible_sliders = nearest & sliders;

        // 2. Broadcast slider information across their rays.

        rays.mask(visible_sliders);
        rays.ray_broadcast();

        // 3. Rotate slider information by 180 degrees.

        rays.rotate_180();

        // 4. Mask slider information to valid ray extent.

        rays.mask(valid_ray_extent.without_knights());

        // 5. Apply slider information to NNUE threat inputs.

        self.update_threat_inputs(square, &rays, add);

        // 6. Apply slider information to attack tables.

        self.bitlist ^= rays.to_mailbox(square).to_bitlist_array();
    }

    fn update_threat_inputs(&mut self, square: Square, rays: &PieceIndexRays, add: bool) {
        let white_king = self.king_square(Colour::White);
        let black_king = self.king_square(Colour::Black);

        let perm = square.ray_perm();

        let perm_valid = {
            use std::simd::{u8x64, cmp::SimdPartialEq};
            let perm = unsafe { std::mem::transmute::<[Option<Square>; 64], u8x64>(*perm) };
            RayMask::from(perm.simd_ne(u8x64::splat(0)))
        };

        let mut slider_info = (perm_valid & rays.occupied()).into_inner();
        while slider_info != 0 {
            let j = slider_info.trailing_zeros();
            slider_info &= slider_info - 1;

            let j_sq = unsafe { Square::from_u8_unchecked(j as u8) };
            let Some(piece_index) = rays[j_sq] else { unreachable!() };

            let piece = self.piece_from_bit(piece_index);
            let from_square = self.square_of_piece(piece_index);
            let Some(to_square) = perm[j as usize] else { unreachable!() };
            let from_colour = piece_index.colour();
            let to_colour = self.colour_from_square(to_square);

            if add {
                self.eval.add_threat(
                    piece,
                    from_square,
                    to_square,
                    from_colour,
                    to_colour,
                    white_king,
                    black_king,
                );
            } else {
                self.eval.remove_threat(
                    piece,
                    from_square,
                    to_square,
                    from_colour,
                    to_colour,
                    white_king,
                    black_king,
                );
            }
        }
    }

    fn update_sliders_on_move(&mut self, f_square: Square, t_square: Square) {
        let mut f_rays = self.index.to_rays(f_square);
        let mut t_rays = {
            let mut index = self.index.clone();
            index[f_square] = None;
            index.to_rays(t_square)
        };
        let f_valid_ray_extent = f_rays.occupied().mask_to_nearest();
        let t_valid_ray_extent = t_rays.occupied().mask_to_nearest();

        // 1. Detect all eligible sliders that can see the focus square.

        let f_nearest = f_rays.occupied().nearest();
        let t_nearest = t_rays.occupied().nearest();
        let f_sliders = f_rays.sliders(&self.piecemask);
        let t_sliders = t_rays.sliders(&self.piecemask);
        let f_visible_sliders = f_nearest & f_sliders;
        let t_visible_sliders = t_nearest & t_sliders;

        // 2. Broadcast slider information across their rays.

        f_rays.mask(f_visible_sliders);
        t_rays.mask(t_visible_sliders);
        f_rays.ray_broadcast();
        t_rays.ray_broadcast();

        // 3. Rotate slider information by 180 degrees.

        f_rays.rotate_180();
        t_rays.rotate_180();

        // 4. Mask slider information to valid ray extent.

        f_rays.mask(f_valid_ray_extent.without_knights());
        t_rays.mask(t_valid_ray_extent.without_knights());

        // 5. Apply slider information to NNUE threat inputs.

        self.update_threat_inputs(f_square, &f_rays, true);
        self.update_threat_inputs(t_square, &t_rays, false);

        // 6. Apply slider information to attack tables.

        self.bitlist ^= f_rays.to_mailbox(f_square).to_bitlist_array();
        self.bitlist ^= t_rays.to_mailbox(t_square).to_bitlist_array();
    }
}
