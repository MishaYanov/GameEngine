use renderer::{EditorLine, EditorVisuals, MAX_EDITOR_LINES};
use runtime::{
	SceneData,
	npc_navigation::{NavigationAgent, NavigationPortalState},
	scene_data::ValidatedScene,
};
use std::{
	cell::RefCell,
	collections::{HashMap, HashSet},
	sync::{Arc, Weak},
};

const LINE_BUDGET: usize = 4_096;
const PORTAL_BUDGET: usize = LINE_BUDGET / 2;
const OPEN_CELL: [f32; 4] = [0.26, 0.65, 1.0, 0.86];
const LOW_CELL: [f32; 4] = [0.36, 0.42, 0.58, 0.78];
const OPEN_PORTAL: [f32; 4] = [0.35, 1.0, 0.52, 1.0];
const CLOSED_PORTAL: [f32; 4] = [1.0, 0.32, 0.32, 1.0];
const LIMITED_PORTAL: [f32; 4] = [1.0, 0.64, 0.27, 1.0];

#[derive(Default)]
pub(super) struct NavigationOverlay {
	cache: RefCell<NavigationOverlayCache>,
}

#[derive(Default)]
struct NavigationOverlayCache {
	document: Weak<SceneData>,
	lines: Vec<EditorLine>,
}

impl NavigationOverlay {
	pub(super) fn append(
		&self,
		document: &Arc<SceneData>,
		validated: ValidatedScene<'_>,
		visuals: &mut EditorVisuals,
		dpi: f64,
	) {
		let mut cache = self.cache.borrow_mut();
		let document_stamp = Arc::downgrade(document);
		if !cache.document.ptr_eq(&document_stamp) {
			cache.lines = debug_lines(validated);
			cache.document = document_stamp;
		}
		let available = MAX_EDITOR_LINES.saturating_sub(visuals.lines.len());
		visuals
			.lines
			.extend(cache.lines.iter().take(available).map(|line| EditorLine {
				width: (line.width * dpi as f32).clamp(1.0, 32.0),
				..*line
			}));
	}
}

fn debug_lines(validated: ValidatedScene<'_>) -> Vec<EditorLine> {
	let document = validated.data();
	let Some(navigation) = &document.navigation else {
		return Vec::new();
	};
	let mut closed = HashSet::new();
	if !navigation.source().gates.is_empty() {
		let activation = validated.effective_activation();
		let objects: HashMap<_, _> = document
			.entities
			.iter()
			.enumerate()
			.map(|(index, object)| (&object.key, (index, object)))
			.collect();
		for gate in &navigation.source().gates {
			let object = objects.get(&gate.entity);
			let active = object
				.is_some_and(|(index, _)| activation.as_ref().is_none_or(|states| states[*index]));
			if gate.blocks(object.map(|(_, object)| *object), active) {
				closed.insert(gate.entity.clone());
			}
		}
	}
	let debug = navigation
		.mesh()
		.debug_geometry(NavigationAgent::default(), &closed)
		.expect("default navigation agent dimensions are valid");
	let mut lines = Vec::new();
	for portal in debug.portals.iter().take(PORTAL_BUDGET) {
		let color = match portal.state {
			NavigationPortalState::Passable => OPEN_PORTAL,
			NavigationPortalState::Closed => CLOSED_PORTAL,
			NavigationPortalState::InsufficientClearance => LIMITED_PORTAL,
		};
		lines.push(debug_line(portal.edge, color, 2.6));
	}
	for cell in &debug.cells {
		if lines.len() + cell.corners.len() > LINE_BUDGET {
			break;
		}
		let color = if cell.fits { OPEN_CELL } else { LOW_CELL };
		for edge in 0..cell.corners.len() {
			lines.push(debug_line(
				[
					cell.corners[edge],
					cell.corners[(edge + 1) % cell.corners.len()],
				],
				color,
				1.25,
			));
		}
	}
	lines
}

fn debug_line([mut start, mut end]: [[f32; 3]; 2], color: [f32; 4], width: f32) -> EditorLine {
	start[1] += 0.025;
	end[1] += 0.025;
	EditorLine {
		start,
		end,
		color,
		width,
		depth_test: true,
	}
}
