use engine_core::{
	material::{
		definition::{MaterialDefinition, MaterialParameters, MaterialValue},
		effect::{MAX_EXPRESSIONS, MaterialEffect},
		shader_graph::ShaderGraph,
	},
	material_graph::MaterialGraph,
};
use serde_json::{Value, json};

fn graph(nodes: &[Value], output: &str) -> Value {
	let list = nodes
		.iter()
		.enumerate()
		.map(|(i, source)| {
			let mut node = source.clone();
			node["position"] = json!({"x": 240 * i, "y": 100});
			node
		})
		.collect::<Vec<_>>();
	json!({"version":2, "nodes":list, "base_color":output})
}

fn load(graph: &Value) -> Result<MaterialDefinition, String> {
	MaterialDefinition::from_json(
		json!({
			"schema_version":1,
			"parameters":{"accent":{"type":"color","value":[0.8,0.5,0.2,1]}},
			"shader_graph":graph
		})
		.to_string(),
	)
}

#[test]
fn graph_and_text_share_compiled_words_parameters_and_preview() {
	let input = graph(
		&[
			json!({"id":"shade","op":"mix","a":"base","b":"color","weight":"u"}),
			json!({"id":"color","op":"parameter","name":"accent"}),
			json!({"id":"u","op":"u"}),
			json!({"id":"base","op":"base"}),
		],
		"shade",
	);
	let material = load(&input).unwrap();
	let text: MaterialEffect = serde_json::from_value(json!({
		"version":1, "expressions":[{"op":"base"},{"op":"parameter","name":"accent"},{"op":"u"},
			{"op":"mix","a":0,"b":1,"weight":2}],"base_color":3
	}))
	.unwrap();
	let program = material
		.compile_effect(&material.parameters)
		.unwrap()
		.unwrap();
	let reference = text.compile(&material.parameters).unwrap();
	assert_eq!(program.words(), reference.words());
	assert_eq!(program.reflection, reference.reflection);
	assert_eq!(
		program.preview(0.).unwrap().rgb,
		reference.preview(0.).unwrap().rgb
	);
	assert_eq!(
		material,
		MaterialDefinition::from_json(material.to_json().unwrap()).unwrap()
	);
	let mut conflicting = material;
	conflicting.effect = Some(text);
	assert!(conflicting.to_json().is_err());
}

#[test]
fn shared_outputs_reuse_the_last_available_register() {
	let mut nodes = vec![json!({"id":"n0","op":"base"})];
	for i in 1..MAX_EXPRESSIONS {
		let prior = format!("n{}", i - 1);
		nodes.push(json!({"id":format!("n{i}"), "op":"add", "a":prior, "b":prior}));
	}
	let last = format!("n{}", MAX_EXPRESSIONS - 1);
	let mut input = graph(&nodes, &last);
	input["emission"] = json!(last);
	let material = load(&input).unwrap();
	let program = material
		.compile_effect(&material.parameters)
		.unwrap()
		.unwrap();
	let count = MAX_EXPRESSIONS as u32;
	assert_eq!(program.words()[0], [count, count - 1, count - 1, 0]);
	nodes.push(json!({"id":"overflow", "op":"invert", "input":last}));
	assert!(
		load(&graph(&nodes, "overflow"))
			.unwrap_err()
			.contains("expressions")
	);
}

#[test]
fn direct_compilers_bound_names_and_identify_invalid_output_nodes() {
	let name = "a".repeat(4096);
	let values = MaterialParameters::from([(name.clone(), MaterialValue::Color([1.; 4]))]);
	let source: ShaderGraph = serde_json::from_value(graph(
		&[json!({"id":"p","op":"parameter","name":name})],
		"p",
	))
	.unwrap();
	let text: MaterialEffect = serde_json::from_value(json!({
		"version":1, "expressions":[{"op":"parameter","name":name}], "base_color":0
	}))
	.unwrap();
	for error in [
		source.compile(&values).unwrap_err(),
		text.compile(&values).unwrap_err(),
	] {
		assert!(error.contains("parameter ID"));
		assert!(!error.contains(&name));
	}
	let scalar = graph(&[json!({"id":"clock","op":"time"})], "clock");
	let error = load(&scalar).unwrap_err();
	assert!(error.contains("clock") && error.contains("base_color"));
}

#[test]
fn subgraphs_are_specialized_per_call_and_may_not_recurse() {
	let mut input = graph(
		&[
			json!({"id":"base","op":"base"}),
			json!({"id":"a","op":"call","name":"flip","input":"base"}),
			json!({"id":"b","op":"call","name":"flip","input":"a"}),
		],
		"b",
	);
	let body = graph(
		&[
			json!({"id":"arg","op":"input"}),
			json!({"id":"inverse","op":"invert","input":"arg"}),
		],
		"inverse",
	);
	input["subgraphs"] = json!([{"id":"flip","nodes":body["nodes"],"output":"inverse"}]);
	let material = load(&input).unwrap();
	let words = material
		.compile_effect(&material.parameters)
		.unwrap()
		.unwrap()
		.words();
	assert_eq!(words[0], [3, 2, 255, 0]);
	assert_eq!(words[2], [12, 0, 0, 0]);
	assert_eq!(words[3], [12, 1, 0, 0]);
	let mut expanded = input.clone();
	for i in 0..7 {
		let next = format!("repeat{i}");
		let function = &mut expanded["subgraphs"][0];
		let extra =
			json!({"id":next, "op":"invert","input":function["output"], "position":{"x":0,"y":0}});
		function["nodes"].as_array_mut().unwrap().push(extra);
		function["output"] = json!(next);
	}
	assert!(load(&expanded).unwrap_err().contains("16 expressions"));
	let node = &mut input["subgraphs"][0]["nodes"][1];
	node["op"] = json!("call");
	node["name"] = json!("flip");
	assert!(load(&input).unwrap_err().contains("Nested"));
}

#[test]
fn graph_rejects_invalid_wiring_and_attributes_with_actionable_diagnostics() {
	let cycle = graph(&[json!({"id":"bad","op":"invert","input":"bad"})], "bad");
	assert!(load(&cycle).unwrap_err().contains("Cycle"));
	let bad_weight = graph(
		&[
			json!({"id":"base","op":"base"}),
			json!({"id":"blend","op":"mix","a":"base","b":"base","weight":"base"}),
		],
		"blend",
	);
	assert!(load(&bad_weight).unwrap_err().contains("blend"));
	for invalid in [
		graph(&[json!({"id":"base","op":"base","unknown":42})], "base"),
		graph(&[json!({"id":"base","op":"base"})], "missing"),
		graph(&[json!({"id":"a","op":"float","value":1})], "a"),
		graph(
			&[json!({"id":"a","op":"base"}), json!({"id":"a","op":"base"})],
			"a",
		),
		graph(
			&[json!({"id":"a","op":"base"}), json!({"id":"b","op":"base"})],
			"a",
		),
	] {
		assert!(load(&invalid).is_err(), "{invalid}");
	}
}

#[test]
fn migration_retains_the_legacy_multiplier_and_source_positions() {
	let legacy: MaterialGraph = serde_json::from_value(json!({
		"version":1, "domain":"shader", "nodes":[
			{"id":"c","kind":"shader.color","position":{"x":0,"y":10},"values":{"red":1,"green":0.5,"blue":0.25}},
			{"id":"m","kind":"shader.multiply","position":{"x":250,"y":0},"values":{"factor":0.5}},
			{"id":"o","kind":"shader.output","position":{"x":500,"y":10},"values":{}}
		],"connections":[
			{"id":"a","from":{"node":"c","port":"color"},"to":{"node":"m","port":"value"}},
			{"id":"b","from":{"node":"m","port":"result"},"to":{"node":"o","port":"color"}}
		]
	})).unwrap();
	let migrated = ShaderGraph::migrate(&legacy).unwrap();
	assert_eq!(legacy.compile_base_color().unwrap(), [0.5, 0.25, 0.125, 1.]);
	assert_eq!(migrated.nodes[0].position, legacy.nodes[0].position);
	let result = migrated
		.compile(&Default::default())
		.unwrap()
		.preview(0.)
		.unwrap();
	assert_eq!(&result.rgb[..3], &[186, 136, 99]);

	// A valid edge position and an existing generated-style ID must both survive.
	let mut edge = legacy;
	edge.nodes[0].id = "legacy-factor-1".into();
	edge.connections[0].from.node = edge.nodes[0].id.clone();
	edge.nodes[1].position.x = -1_000_000.;
	edge.nodes[1].position.y = 1_000_000.;
	let migrated = ShaderGraph::migrate(&edge).unwrap();
	assert_eq!(migrated.nodes[0].id, edge.nodes[0].id);
	assert_ne!(migrated.nodes[1].id, edge.nodes[0].id);
	assert_eq!(migrated.nodes[2].position, edge.nodes[1].position);
	assert_eq!(
		migrated
			.compile(&Default::default())
			.unwrap()
			.preview(0.)
			.unwrap()
			.rgb,
		result.rgb
	);
}
