use cozy_chess::{Board, Move};

pub struct Node {
    pub board: Board,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub move_from_parent: Option<Move>,
    pub visits: u32,
    pub wdl_sum: f32,
    pub is_expanded: bool,
    pub piece_count: u8,
}

impl Node {
    pub fn new(board: Board, parent: Option<usize>, mv: Option<Move>) -> Self {
        let piece_count = board.occupied().len() as u8;
        Self {
            board,
            parent,
            children: vec![],
            move_from_parent: mv,
            visits: 0,
            wdl_sum: 0.0,
            is_expanded: false,
            piece_count,
        }
    }
    pub fn wdl_average(&self) -> f32 {
        if self.visits == 0 {
            return 0.0;
        }
        self.wdl_sum / self.visits as f32
    }
}
