use cozy_chess::Board;
use pyrrhic_rs::TableBases;
use crate::Adapter;

pub struct Rng { state: u64 }
impl Rng {
    pub fn new(seed: u64) -> Self { Self { state: seed } }
    pub fn next_usize(&mut self) -> usize {
        self.state = self.state.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.state >> 33) as usize
    }
}

pub fn rollout(board: &Board, tb: &Option<TableBases<Adapter>>, rng: &mut Rng) -> f32 {
    let mut board = board.clone();

    // 1. Tablebase check
    if board.occupied().len() <= 5 {
        if let Some(tb) = tb {
            let white = board.colors(cozy_chess::Color::White).0;
            let black = board.colors(cozy_chess::Color::Black).0;
            let kings = board.pieces(cozy_chess::Piece::King).0;
            let queens = board.pieces(cozy_chess::Piece::Queen).0;
            let rooks = board.pieces(cozy_chess::Piece::Rook).0;
            let bishops = board.pieces(cozy_chess::Piece::Bishop).0;
            let knights = board.pieces(cozy_chess::Piece::Knight).0;
            let pawns = board.pieces(cozy_chess::Piece::Pawn).0;
            let rule50 = board.halfmove_clock() as u32;
            let turn = board.side_to_move() == cozy_chess::Color::White;

            if let Ok(wdl) = tb.probe_wdl(white, black, kings, queens, rooks, bishops, knights, pawns, rule50, turn) {
                return match wdl {
                    pyrrhic_rs::WdlProbeResult::Win | pyrrhic_rs::WdlProbeResult::CursedWin => 1.0,
                    pyrrhic_rs::WdlProbeResult::Draw => 0.5,
                    pyrrhic_rs::WdlProbeResult::Loss | pyrrhic_rs::WdlProbeResult::BlessedLoss => 0.0,
                };
            }
        }
    }

    // Rollout loop
    loop {
        // 2. Terminal checks
        let mut moves = vec![];
        board.generate_moves(|pm| { for mv in pm { moves.push(mv); } false });

        if moves.is_empty() {
            return if board.checkers().is_empty() { 0.5 } else { 0.0 };
        }

        if board.halfmove_clock() >= 100 {
            return 0.5;
        }

        // 3. Random move
        let idx = rng.next_usize() % moves.len();
        board.play(moves[idx]);
    }
}

