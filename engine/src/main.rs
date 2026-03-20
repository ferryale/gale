use cozy_chess::*;
use vampirc_uci::{parse_one, UciMessage};
use std::io::{self, BufRead};
use std::str::FromStr;

mod search;

#[derive(Clone)]
struct Adapter;

fn to_color(c: pyrrhic_rs::Color) -> Color {
    match c {
        pyrrhic_rs::Color::White => Color::White,
        pyrrhic_rs::Color::Black => Color::Black,
    }
}

fn tb_square(i: u64) -> Square {
    Square::index(i as usize)
}

impl pyrrhic_rs::EngineAdapter for Adapter {
    fn pawn_attacks(color: pyrrhic_rs::Color, sq: u64) -> u64 {
        get_pawn_attacks(tb_square(sq), to_color(color)).0
    }
    fn knight_attacks(sq: u64) -> u64 {
        get_knight_moves(tb_square(sq)).0
    }
    fn bishop_attacks(sq: u64, occ: u64) -> u64 {
        get_bishop_moves(tb_square(sq), BitBoard(occ)).0
    }
    fn rook_attacks(sq: u64, occ: u64) -> u64 {
        get_rook_moves(tb_square(sq), BitBoard(occ)).0
    }
    fn queen_attacks(sq: u64, occ: u64) -> u64 {
        (get_bishop_moves(tb_square(sq), BitBoard(occ))
            | get_rook_moves(tb_square(sq), BitBoard(occ))).0
    }
    fn king_attacks(sq: u64) -> u64 {
        get_king_moves(tb_square(sq)).0
    }
}

fn parse_position(line: &str) -> Board {
    if line.contains("startpos") {
        let mut board = Board::default();
        if let Some(idx) = line.find("moves ") {
            for mv in line[idx + 6..].split_whitespace() {
                if let Ok(m) = Move::from_str(mv) {
                    board.play(m);
                }
            }
        }
        board
    } else if let Some(idx) = line.find("fen ") {
        let rest = &line[idx + 4..];
        let fen = if let Some(moves_idx) = rest.find(" moves ") {
            &rest[..moves_idx]
        } else {
            rest
        };
        let mut board = Board::from_str(fen.trim()).unwrap_or(Board::default());
        if let Some(idx) = rest.find("moves ") {
            for mv in rest[idx + 6..].split_whitespace() {
                if let Ok(m) = Move::from_str(mv) {
                    board.play(m);
                }
            }
        }
        board
    } else {
        Board::default()
    }
}

fn main() {
    let tb_path = std::env::var("TB_PATH")
        .unwrap_or_else(|_| "../data/syzygy/3-4-5".to_string());
    let tb = pyrrhic_rs::TableBases::<Adapter>::new(&tb_path).ok();
    let data_path = std::env::var("DATA_PATH")
        .unwrap_or_else(|_| "../data".to_string());
    let mut writer = search::storage::PositionWriter::new(&data_path, 10_000);

    let mut board = Board::default();
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        match parse_one(&line) {
            UciMessage::Uci => {
                println!("id name Gale");
                println!("id author Ale");
                println!("uciok");
            }
            UciMessage::IsReady => println!("readyok"),
            UciMessage::Position { .. } => {
                board = parse_position(&line);
            }
            UciMessage::Go { .. } => {
                let (mv, positions) = search::mcts::search(&board, &tb, 100);
                
                // Store extracted positions
                for (pos_board, wdl, pc) in positions {
                    writer.push(&pos_board, wdl, pc);
                }
                writer.flush_all();

                let mv = mv.or_else(|| {
                    let mut first = None;
                    board.generate_moves(|moves| {
                        if let Some(m) = moves.into_iter().next() {
                            first = Some(m);
                        }
                        false
                    });
                    first
                });
                if let Some(m) = mv {
                    println!("bestmove {}", m);
                }
            }
            UciMessage::Quit => break,
            _ => {}
        }
    }
}
