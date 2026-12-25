//! Meshes of blocks: they join along equal sides, and any other contact is refused.
use engine_elements_solid::*;

fn quad(corners: [[f64; 2]; 4], divisions: [usize; 2], cell: Cell) -> Block {
    Block {
        cell,
        material: 0,
        corners: corners.iter().map(|c| [c[0], c[1], 0.0]).collect(),
        divisions: divisions.to_vec(),
    }
}

/// Rectangle by its lower left and upper right corners.
fn rectangle(low: [f64; 2], high: [f64; 2], divisions: [usize; 2]) -> Block {
    let corners = [low, [high[0], low[1]], high, [low[0], high[1]]];
    quad(corners, divisions, Cell::Quad4)
}

const PLANE: Domain = Domain::PlaneStrain { thickness: 1.0 };

#[test]
fn blocks_join_along_their_sides() {
    // A slope: a trapezoid on a rectangle, turned so that its first side is another one.
    let ground = rectangle([0.0, 0.0], [7.0, 0.9], [7, 2]);
    let hill = [[4.1, 2.3], [0.0, 2.3], [0.0, 0.9], [7.0, 0.9]];
    for (cell, nodes) in [(Cell::Quad4, 8 * 6), (Cell::Quad8, 15 * 11 - 7 * 5)] {
        let mut blocks = [ground.clone(), quad(hill, [7, 3], cell)];
        blocks[0].cell = cell;
        let mesh = Mesh::from_blocks(PLANE, &blocks).unwrap();
        assert_eq!((mesh.nodes().len(), mesh.cells().len()), (nodes, 35));
        assert_eq!(mesh.boundary_faces().len(), 2 * (7 + 5));
        let counts = blocks.iter().map(Block::count);
        let (n, e) = counts.fold((0, 0), |sum, c| (sum.0 + c.0, sum.1 + c.1));
        assert!(n >= nodes && e == 35);
        let on_top = mesh.faces_where(|x| x[1] > 2.3 - 1e-9);
        assert_eq!(on_top.len(), 7);
    }
    let corners = |z: f64| [[0.0, 0.0, z], [2.0, 0.0, z], [2.0, 3.0, z], [0.0, 3.0, z]];
    let cube = |low: f64, high: f64, layers: usize| Block {
        cell: Cell::Hex8,
        material: 0,
        corners: [corners(low), corners(high)].concat(),
        divisions: vec![2, 3, layers],
    };
    let mesh = Mesh::from_blocks(Domain::Solid, &[cube(0.0, 1.0, 2), cube(1.0, 5.0, 1)]).unwrap();
    assert_eq!((mesh.nodes().len(), mesh.cells().len()), (3 * 4 * 4, 18));
    let mut finer = cube(1.0, 5.0, 1);
    finer.divisions = vec![2, 6, 1];
    let error = Mesh::from_blocks(Domain::Solid, &[cube(0.0, 1.0, 2), finer]).unwrap_err();
    assert!(error.message.contains("different divisions"), "{error:?}");
}

#[test]
fn bad_blocks_say_what_to_change() {
    let first = rectangle([0.0, 0.0], [2.0, 1.0], [2, 1]);
    let refused = |second: Block, words: &str| {
        let error = Mesh::from_blocks(PLANE, &[first.clone(), second]).unwrap_err();
        assert!(error.message.contains(words), "{}\n{words}", error.message);
    };
    let above = |divisions| rectangle([0.0, 1.0], [2.0, 2.0], divisions);
    refused(above([3, 1]), "touch at (0.6666666666666666, 1)");
    refused(above([4, 1]), "touch at (0.5, 1)");
    refused(first.clone(), "overlap at (");
    refused(above([0, 1]), "Block 1: Every division");
    refused(
        rectangle([0.0, 2.0], [2.0, 1.0], [2, 1]),
        "Block 1: Quad4 is folded",
    );
    let mut triangles = above([2, 1]);
    triangles.cell = Cell::Tri6;
    refused(triangles, "Block 1: A block is divided into quadrilaterals");
    // Half of a side is also different divisions.
    refused(
        rectangle([2.0, -1.0], [3.0, 1.0], [1, 1]),
        "touch at (2, 0)",
    );
}
