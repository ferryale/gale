use cozy_chess::{Board, Move};
use crate::search::node::Node;
use crate::search::rollout::{rollout, Rng};
use crate::Adapter;
use pyrrhic_rs::TableBases;

pub const C: f32 = 1.41;
pub const MIN_VISITS: u32 = 10;
pub const TARGET_PIECE_COUNTS: &[u8] = &[6, 7, 8];

pub struct MctsTree { pub nodes: Vec<Node> }

impl MctsTree {
    pub fn new(root_board: Board) -> Self {
        Self { nodes: vec![Node::new(root_board, None, None)] }
    }
}

pub fn ucb_score(node: &Node, parent_visits: u32) -> f32 {
    if node.visits == 0 { return f32::INFINITY; }
    node.wdl_average() + C * ((parent_visits as f32).ln() / node.visits as f32).sqrt()
}

pub fn select(tree: &MctsTree) -> usize {
    let mut current = 0;
    loop {
        let node = &tree.nodes[current];
        if !node.is_expanded || node.children.is_empty() { return current; }
        let pv = node.visits;
        current = *node.children.iter().max_by(|&&a, &&b| {
            ucb_score(&tree.nodes[a], pv).partial_cmp(&ucb_score(&tree.nodes[b], pv)).unwrap()
        }).unwrap();
    }
}

pub fn expand(tree: &mut MctsTree, node_idx: usize) {
    let board = tree.nodes[node_idx].board.clone();
    let mut moves = vec![];
    board.generate_moves(|pm| { for mv in pm { moves.push(mv); } false });
    for mv in moves {
        let mut nb = board.clone();
        nb.play(mv);
        let child = Node::new(nb, Some(node_idx), Some(mv));
        let idx = tree.nodes.len();
        tree.nodes.push(child);
        tree.nodes[node_idx].children.push(idx);
    }
    tree.nodes[node_idx].is_expanded = true;
}

pub fn backpropagate(tree: &mut MctsTree, node_idx: usize, mut wdl: f32) {
    let mut current = Some(node_idx);
    while let Some(idx) = current {
        tree.nodes[idx].visits += 1;
        tree.nodes[idx].wdl_sum += wdl;
        wdl = 1.0 - wdl;
        current = tree.nodes[idx].parent;
    }
}

pub fn best_move(tree: &MctsTree) -> Option<Move> {
    tree.nodes[0].children.iter()
        .max_by_key(|&&idx| tree.nodes[idx].visits)
        .and_then(|&idx| tree.nodes[idx].move_from_parent)
}

pub fn extract_positions(tree: &MctsTree) -> Vec<(Board, f32, u8)> {
    tree.nodes.iter()
        .filter(|n| n.visits >= MIN_VISITS && TARGET_PIECE_COUNTS.contains(&n.piece_count))
        .map(|n| (n.board.clone(), n.wdl_average(), n.piece_count))
        .collect()
}

pub fn search(
    board: &Board,
    tb: &Option<TableBases<Adapter>>,
    n_rollouts: u32,
) -> (Option<Move>, Vec<(Board, f32, u8)>) {
    let mut tree = MctsTree::new(board.clone());
    let mut rng = Rng::new(42);
    for _ in 0..n_rollouts {
        let selected = select(&tree);
        if tree.nodes[selected].visits > 0 {
            expand(&mut tree, selected);
            let node_to_rollout = tree.nodes[selected].children
                .first().copied().unwrap_or(selected);
            let wdl = rollout(&tree.nodes[node_to_rollout].board, tb, &mut rng);
            backpropagate(&mut tree, node_to_rollout, wdl);
        } else {
            let wdl = rollout(&tree.nodes[selected].board, tb, &mut rng);
            backpropagate(&mut tree, selected, wdl);
        }
    }
    (best_move(&tree), extract_positions(&tree))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cozy_chess::Board;
    use std::str::FromStr;

    #[test]
    fn test_ucb_returns_infinity_for_unvisited_node() {
        let node = Node::new(Board::default(), None, None);
        assert_eq!(ucb_score(&node, 10), f32::INFINITY);
    }

    #[test]
    fn test_ucb_higher_wdl_scores_higher() {
        let mut good = Node::new(Board::default(), None, None);
        good.visits = 100; good.wdl_sum = 80.0;
        let mut bad = Node::new(Board::default(), None, None);
        bad.visits = 100; bad.wdl_sum = 20.0;
        assert!(ucb_score(&good, 1000) > ucb_score(&bad, 1000));
    }

    #[test]
    fn test_node_piece_count_starting_position() {
        let node = Node::new(Board::default(), None, None);
        assert_eq!(node.piece_count, 32);
    }

    #[test]
    fn test_node_piece_count_endgame() {
        // Correct FEN for test: "4k3/8/8/8/8/8/8/4K3 w - - 0 1"
        let board = Board::from_str("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let node = Node::new(board, None, None);
        assert_eq!(node.piece_count, 2);
    }

    #[test]
    fn test_node_wdl_average_no_visits() {
        let node = Node::new(Board::default(), None, None);
        assert_eq!(node.wdl_average(), 0.0);
    }

    #[test]
    fn test_node_wdl_average_correct() {
        let mut node = Node::new(Board::default(), None, None);
        node.visits = 4; node.wdl_sum = 3.0;
        assert!((node.wdl_average() - 0.75).abs() < 1e-6);
    }

    #[test]
    fn test_expansion_starting_position_has_20_moves() {
        let mut tree = MctsTree::new(Board::default());
        expand(&mut tree, 0);
        assert_eq!(tree.nodes[0].children.len(), 20);
    }

    #[test]
    fn test_expansion_marks_node_expanded() {
        let mut tree = MctsTree::new(Board::default());
        expand(&mut tree, 0);
        assert!(tree.nodes[0].is_expanded);
    }

    #[test]
    fn test_expansion_children_have_correct_parent() {
        let mut tree = MctsTree::new(Board::default());
        expand(&mut tree, 0);
        for &idx in &tree.nodes[0].children {
            assert_eq!(tree.nodes[idx].parent, Some(0));
        }
    }

    #[test]
    fn test_backpropagation_increments_visits() {
        let mut tree = MctsTree::new(Board::default());
        expand(&mut tree, 0);
        let child = tree.nodes[0].children[0];
        backpropagate(&mut tree, child, 1.0);
        assert_eq!(tree.nodes[0].visits, 1);
        assert_eq!(tree.nodes[child].visits, 1);
    }

    #[test]
    fn test_backpropagation_flips_wdl() {
        let mut tree = MctsTree::new(Board::default());
        expand(&mut tree, 0);
        let child = tree.nodes[0].children[0];
        backpropagate(&mut tree, child, 1.0);
        assert!((tree.nodes[child].wdl_sum - 1.0).abs() < 1e-6);
        assert!((tree.nodes[0].wdl_sum - 0.0).abs() < 1e-6);
    }

    #[test]
    fn test_rollout_returns_valid_wdl() {
        let mut rng = Rng::new(42);
        let wdl = rollout(&Board::default(), &None, &mut rng);
        assert!(wdl == 0.0 || wdl == 0.5 || wdl == 1.0);
    }

    #[test]
    fn test_search_returns_legal_move() {
        let board = Board::default();
        let (mv, _) = search(&board, &None, 50);
        assert!(mv.is_some());
        let mv = mv.unwrap();
        let mut legal = vec![];
        board.generate_moves(|pm| { for m in pm { legal.push(m); } false });
        assert!(legal.contains(&mv));
    }

    #[test]
    fn test_extracted_positions_in_target_piece_counts() {
        let board = Board::from_str("8/8/8/3k4/3r4/3K4/3R4/8 w - - 0 1").unwrap();
        let (_, positions) = search(&board, &None, 200);
        for (_, _, pc) in &positions {
            assert!(TARGET_PIECE_COUNTS.contains(pc));
        }
    }
}
