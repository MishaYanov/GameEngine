use super::*;

#[test]
fn mixed_diagonals_survive_duplicated_material_vertices_and_triangle_order() {
	let a = [-2., 4., 3.];
	let b = [0., 5., 3.];
	let c = [2., 6., 3.];
	let d = [-2., 1., 6.];
	let e = [0., 7., 6.];
	let f = [2., 2., 6.];
	let grid = measure(&[[a, b, e], [c, e, f], [d, e, a], [b, c, e]]).unwrap();
	assert_eq!(grid.offset, [-2., 0., 3.]);
	assert_eq!(grid.cell_size, [2., 3.]);
	assert_eq!(&*grid.heights, &[4., 5., 6., 1., 7., 2.]);
	assert_eq!(&*grid.diagonals, &[0, 1]);
}

#[test]
fn incomplete_overlapping_and_stacked_surfaces_are_rejected() {
	let a = [0., 0., 0.];
	let b = [1., 0., 0.];
	let c = [0., 0., 1.];
	let d = [1., 0., 1.];
	assert!(measure(&[[a, b, c]]).is_err());
	assert!(measure(&[[a, b, c], [a, b, c]]).is_err());
	assert!(measure(&[[a, b, c], [a, b, d]]).is_err());
	assert!(measure(&[[a, b, c], [[1., 2., 0.], c, d]]).is_err());
}
