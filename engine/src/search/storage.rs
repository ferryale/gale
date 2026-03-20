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

    pub fn counts(&self) -> &HashMap<u8, u64> {
        &self.counts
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

// ... existing code ...
    pub fn flush_all(&mut self) {
        let piece_counts: Vec<u8> = self.buffers.keys().copied().collect();
        for pc in piece_counts {
            self.flush(pc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cozy_chess::Board;
    use std::str::FromStr;
    use std::fs;
    use std::io::Read;

    #[test]
    fn test_packed_position_size_is_36_bytes() {
        assert_eq!(std::mem::size_of::<PackedPosition>(), 36);
    }

    #[test]
    fn test_wdl_win_quantizes_to_255() {
        let board = Board::default();
        let pos = PackedPosition::from_board(&board, 1.0);
        assert_eq!(pos.wdl, 255);
    }

    #[test]
    fn test_wdl_loss_quantizes_to_0() {
        let board = Board::default();
        let pos = PackedPosition::from_board(&board, 0.0);
        assert_eq!(pos.wdl, 0);
    }

    #[test]
    fn test_wdl_draw_quantizes_to_128() {
        let board = Board::default();
        let pos = PackedPosition::from_board(&board, 0.5);
        assert_eq!(pos.wdl, 128);
    }

    #[test]
    fn test_piece_count_correct_starting_position() {
        let board = Board::default();
        let pos = PackedPosition::from_board(&board, 0.5);
        assert_eq!(pos.piece_count, 32);
    }

    #[test]
    fn test_piece_count_correct_endgame() {
        let board = Board::from_str("8/8/8/8/8/2K5/8/4k3 w - - 0 1").unwrap();
        let pos = PackedPosition::from_board(&board, 1.0);
        assert_eq!(pos.piece_count, 2);
    }

    #[test]
    fn test_side_to_move_white_sets_bit() {
        let board = Board::from_str("8/8/8/8/8/6K1/8/4k3 w - - 0 1").unwrap();
        let pos = PackedPosition::from_board(&board, 0.5);
        assert_eq!(pos.metadata & 0x80, 0x80);
    }

    #[test]
    fn test_side_to_move_black_clears_bit() {
        let board = Board::from_str("8/8/8/8/8/6K1/8/R3k3 b - - 0 1").unwrap();
        let pos = PackedPosition::from_board(&board, 0.5);
        assert_eq!(pos.metadata & 0x80, 0x00);
    }

    #[test]
    fn test_empty_square_encodes_as_zero() {
        // Starting position: a3 is empty (square index 16)
        let board = Board::default();
        let pos = PackedPosition::from_board(&board, 0.5);
        // square 16 is at byte 8, high nibble
        let val = (pos.squares[8] >> 4) & 0x0F;
        assert_eq!(val, 0);
    }

    #[test]
    fn test_writer_creates_file_on_flush() {
        let dir = std::env::temp_dir().join("gale_test_storage");
        fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_str().unwrap();

        let mut writer = PositionWriter::new(path_str, 10_000);
        let board = Board::default();
        writer.push(&board, 0.5, 6);
        writer.flush_all();

        let file_path = dir.join("positions_6pc.bin");
        assert!(file_path.exists(), "position file should exist after flush");

        // Cleanup
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_writer_file_size_is_multiple_of_36() {
        let dir = std::env::temp_dir().join("gale_test_size");
        fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_str().unwrap();

        let mut writer = PositionWriter::new(path_str, 10_000);
        let board = Board::default();
        for _ in 0..5 {
            writer.push(&board, 0.5, 7);
        }
        writer.flush_all();

        let file_path = dir.join("positions_7pc.bin");
        let metadata = fs::metadata(&file_path).unwrap();
        assert_eq!(metadata.len() % 36, 0);
        assert_eq!(metadata.len(), 5 * 36);

        // Cleanup
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_writer_counts_track_positions_written() {
        let dir = std::env::temp_dir().join("gale_test_counts");
        fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_str().unwrap();

        let mut writer = PositionWriter::new(path_str, 10_000);
        let board = Board::default();
        writer.push(&board, 1.0, 6);
        writer.push(&board, 0.0, 6);
        writer.push(&board, 0.5, 8);
        writer.flush_all();

        assert_eq!(*writer.counts().get(&6).unwrap_or(&0), 2);
        assert_eq!(*writer.counts().get(&8).unwrap_or(&0), 1);

        // Cleanup
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_raw_bytes_readable_as_expected_layout() {
        let dir = std::env::temp_dir().join("gale_test_bytes");
        fs::create_dir_all(&dir).unwrap();
        let path_str = dir.to_str().unwrap();

        let mut writer = PositionWriter::new(path_str, 10_000);
        let board = Board::default();
        writer.push(&board, 1.0, 32); // Pass explicit 32
        writer.flush_all();

        let file_path = dir.join("positions_32pc.bin");
        let mut file = fs::File::open(&file_path).unwrap();
        let mut bytes = vec![0u8; 36];
        file.read_exact(&mut bytes).unwrap();

        // Last byte is piece_count
        assert_eq!(bytes[35], 32); 
        // Third to last byte is wdl (index 34)
        assert_eq!(bytes[34], 255); 

        // Cleanup
        fs::remove_dir_all(&dir).unwrap();
    }
}
