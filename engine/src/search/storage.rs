use bytemuck::{Pod, Zeroable};
use cozy_chess::{Board, Color, Square};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use bytemuck::bytes_of;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct PackedPosition {
    pub squares:    [u8; 32],  // 4 bits per square, 64 squares
    pub metadata:   u8,        // bit 7: side_to_move, bits 4-6: unused, bits 0-3: ep_file (0=none, 1-8=file)
    pub halfmove:   u8,        // halfmove clock
    pub wdl:        u8,        // 0=loss, 128=draw, 255=win
    pub piece_count: u8,       // precomputed piece count
}

impl PackedPosition {
    pub fn from_board(board: &Board, wdl: f32) -> Self {
        let mut squares = [0u8; 32];

        for sq_idx in 0..64usize {
            let sq = Square::index(sq_idx);
            let val: u8 = if let Some(piece) = board.piece_on(sq) {
                let color_offset: u8 = if board.colors(Color::White).has(sq) { 0 } else { 6 };
                piece as u8 + color_offset + 1  // 1-12, 0=empty
            } else {
                0
            };
            if sq_idx % 2 == 0 {
                squares[sq_idx / 2] |= val << 4;
            } else {
                squares[sq_idx / 2] |= val & 0x0F;
            }
        }

        let side_bit: u8 = if board.side_to_move() == Color::White { 0x80 } else { 0 };
        let ep_bits: u8 = board.en_passant()
            .map(|f| f as u8 + 1)
            .unwrap_or(0) & 0x0F;
        let metadata = side_bit | ep_bits;

        let wdl_byte = if wdl >= 0.99 { 255 }
                       else if wdl <= 0.01 { 0 }
                       else { 128 };

        Self {
            squares,
            metadata,
            halfmove: board.halfmove_clock(),
            wdl: wdl_byte,
            piece_count: board.occupied().len() as u8,
        }
    }
}

pub struct PositionWriter {
    base_path: PathBuf,
    buffers: HashMap<u8, Vec<PackedPosition>>,
    buffer_capacity: usize,
    counts: HashMap<u8, u64>,
}

impl PositionWriter {
    pub fn new(base_path: &str, buffer_capacity: usize) -> Self {
        Self {
            base_path: PathBuf::from(base_path),
            buffers: HashMap::new(),
            buffer_capacity,
            counts: HashMap::new(),
        }
    }

    pub fn push(&mut self, board: &Board, wdl: f32, piece_count: u8) {
        let packed = PackedPosition::from_board(board, wdl);
        let buf = self.buffers.entry(piece_count).or_default();
        buf.push(packed);
        if buf.len() >= self.buffer_capacity {
            self.flush(piece_count);
        }
    }

    pub fn flush(&mut self, piece_count: u8) {
        if let Some(buf) = self.buffers.get_mut(&piece_count) {
            if buf.is_empty() { return; }
            let path = self.base_path.join(format!("positions_{}pc.bin", piece_count));
            let mut file = OpenOptions::new()
                .create(true).append(true).open(&path)
                .expect("failed to open position file");
            for pos in buf.iter() {
                file.write_all(bytes_of(pos)).expect("failed to write position");
            }
            *self.counts.entry(piece_count).or_insert(0) += buf.len() as u64;
            buf.clear();
        }
    }

    pub fn flush_all(&mut self) {
        let piece_counts: Vec<u8> = self.buffers.keys().copied().collect();
        for pc in piece_counts {
            self.flush(pc);
        }
    }
}
