//! Intent Layer v1 over stdio: tool schemas carry the intent parameter
//! names, dry runs leave the scene file byte-identical, real runs apply
//! through the scene save path, and invalid parameters are rejected.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use vela_core::Project;
use vela_scene::Scene;

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl Client {
    fn start(root: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vela-mcp"))
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("vela-mcp binary should start");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut client = Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        };
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "vela-intent-test", "version": "0.1.0" }
            }),
        );
        client.notify("notifications/initialized", json!({}));
        client
    }

    fn notify(&mut self, method: &str, params: Value) {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        writeln!(self.stdin, "{message}").expect("write request");
        self.stdin.flush().expect("flush request");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(self.stdin, "{message}").expect("write request");
        self.stdin.flush().expect("flush request");
        loop {
            let mut line = String::new();
            self.stdout
                .read_line(&mut line)
                .expect("read response line");
            assert!(!line.is_empty(), "MCP server closed stdout");
            if let Ok(response) = serde_json::from_str::<Value>(line.trim())
                && response.get("id").and_then(Value::as_u64) == Some(id)
            {
                return response;
            }
        }
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(
            response.get("error").is_none(),
            "tool {name} failed: {response}"
        );
        let text = response["result"]["content"][0]["text"]
            .as_str()
            .expect("tool text");
        serde_json::from_str(text).expect("tool result is JSON")
    }

    fn tool_error(&mut self, name: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn scene_file(root: &Path) -> PathBuf {
    let project = Project::open(root).expect("project");
    project
        .paths()
        .resolve_existing(&project.manifest().main_scene)
        .expect("scene path")
}

#[test]
fn intent_tools_expose_schemas_apply_and_honour_dry_run() {
    let root = std::env::temp_dir().join(format!(
        "vela-mcp-intent-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let project = Project::create(&root, "Intent Test").expect("project");
    let scene_path = project
        .paths()
        .resolve_for_write(&project.manifest().main_scene)
        .expect("scene path");
    Scene::starter_scene().save(&scene_path).expect("scene");
    let project_arg = root.to_string_lossy().into_owned();

    let mut client = Client::start(&root);

    // Schema parity with the CLI subcommands: same parameter names.
    let tools = client.request("tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().expect("tools").clone();
    let schema_keys = |name: &str| -> Vec<String> {
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap_or_else(|| panic!("missing tool {name}"));
        tool["inputSchema"]["properties"]
            .as_object()
            .expect("schema properties")
            .keys()
            .cloned()
            .collect()
    };
    for key in [
        "project",
        "seed",
        "preset",
        "terrainSizeMeters",
        "terrainResolution",
        "terrainIsland",
        "mountainHeightMeters",
        "dryRun",
    ] {
        assert!(
            schema_keys("vela_create_world").iter().any(|k| k == key),
            "vela_create_world missing {key}"
        );
    }
    for key in [
        "project",
        "seed",
        "houseCount",
        "radiusMeters",
        "terrainEntityId",
        "centerX",
        "centerZ",
        "dryRun",
    ] {
        assert!(
            schema_keys("vela_place_village").iter().any(|k| k == key),
            "vela_place_village missing {key}"
        );
    }
    for key in ["project", "mood", "dryRun"] {
        assert!(
            schema_keys("vela_set_mood").iter().any(|k| k == key),
            "vela_set_mood missing {key}"
        );
    }

    let before = std::fs::read(&scene_path).expect("scene bytes");

    // Dry-run create_world: structured summary, file untouched.
    let summary = client.tool(
        "vela_create_world",
        json!({
            "project": project_arg,
            "seed": 7,
            "preset": "Retro Dark Fantasy",
            "terrainSizeMeters": 300,
            "terrainResolution": 32,
            "terrainIsland": false,
            "mountainHeightMeters": 45,
            "dryRun": true
        }),
    );
    assert_eq!(summary["op"], "create_world");
    assert_eq!(summary["dryRun"], true);
    assert_eq!(summary["saved"], false);
    assert_eq!(summary["applied"], false);
    assert_eq!(summary["entitiesCreated"], 1);
    assert_eq!(summary["details"]["preset"], "Retro Dark Fantasy");
    assert_eq!(summary["details"]["terrainResolution"], 32);
    assert_eq!(std::fs::read(&scene_path).unwrap(), before);

    // Real create_world applies terrain + environment.
    let summary = client.tool(
        "vela_create_world",
        json!({
            "project": project_arg,
            "seed": 7,
            "preset": "Retro Dark Fantasy",
            "terrainSizeMeters": 300,
            "terrainResolution": 32,
            "terrainIsland": false,
            "mountainHeightMeters": 45
        }),
    );
    assert_eq!(summary["saved"], true);
    assert_ne!(std::fs::read(&scene_path).unwrap(), before);
    let scene = Scene::load(&scene_path).expect("saved scene");
    assert!(
        scene
            .entities
            .values()
            .any(|entity| entity.name == vela_scene::WORLD_TERRAIN_NAME)
    );
    assert_eq!(
        scene.environment,
        vela_scene::artistic_preset("Retro Dark Fantasy")
    );

    // Dry-run then real set_mood (alias maps to the dark fantasy preset).
    let settled = std::fs::read(&scene_path).unwrap();
    let summary = client.tool(
        "vela_set_mood",
        json!({ "project": project_arg, "mood": "emerald", "dryRun": true }),
    );
    assert_eq!(summary["details"]["preset"], "Emerald Horizons");
    assert_eq!(summary["dryRun"], true);
    assert_eq!(std::fs::read(&scene_path).unwrap(), settled);

    let summary = client.tool(
        "vela_set_mood",
        json!({ "project": project_arg, "mood": "dark-fantasy" }),
    );
    assert_eq!(summary["details"]["preset"], "Retro Dark Fantasy");
    assert_eq!(summary["saved"], true);
    let scene = Scene::load(&scene_path).expect("saved scene");
    assert_eq!(
        scene.environment,
        vela_scene::artistic_preset("Retro Dark Fantasy")
    );

    // Invalid parameters are rejected and write nothing.
    let settled = std::fs::read(&scene_path).unwrap();
    let error = client.tool_error(
        "vela_set_mood",
        json!({ "project": project_arg, "mood": "underwater disco" }),
    );
    assert!(error.get("error").is_some(), "{error}");
    let error = client.tool_error(
        "vela_create_world",
        json!({ "project": project_arg, "terrainSizeMeters": 5 }),
    );
    assert!(error.get("error").is_some(), "{error}");
    let error = client.tool_error(
        "vela_place_village",
        json!({ "project": project_arg, "houseCount": 64, "radiusMeters": 10 }),
    );
    assert!(error.get("error").is_some(), "{error}");
    assert_eq!(std::fs::read(&scene_path).unwrap(), settled);

    // Workspace confinement mirrors the other tools.
    let outside = std::env::temp_dir().to_string_lossy().into_owned();
    let error = client.tool_error(
        "vela_set_mood",
        json!({ "project": outside, "mood": "retro" }),
    );
    assert!(error.get("error").is_some(), "{error}");

    // Dry-run then real place_village on the created terrain.
    let settled = std::fs::read(&scene_path).unwrap();
    let summary = client.tool(
        "vela_place_village",
        json!({ "project": project_arg, "seed": 3, "houseCount": 2, "dryRun": true }),
    );
    assert_eq!(summary["op"], "place_village");
    assert_eq!(
        summary["entitiesAfter"].as_u64().unwrap(),
        summary["entitiesBefore"].as_u64().unwrap() + 1 + 2 * 8
    );
    assert_eq!(std::fs::read(&scene_path).unwrap(), settled);

    let summary = client.tool(
        "vela_place_village",
        json!({ "project": project_arg, "seed": 3, "houseCount": 2 }),
    );
    assert_eq!(summary["saved"], true);
    assert!(summary["details"]["terrainEntityId"].is_number());
    let scene = Scene::load(scene_file(&root)).expect("saved scene");
    let village = scene
        .entities
        .values()
        .find(|entity| entity.name == vela_scene::VILLAGE_NAME)
        .expect("village root");
    let houses: Vec<_> = scene
        .entities
        .values()
        .filter(|entity| entity.parent == Some(village.id))
        .collect();
    assert_eq!(houses.len(), 2);
    for house in &houses {
        assert!(house.name.starts_with("Village House "));
        let parts = scene
            .entities
            .values()
            .filter(|entity| entity.parent == Some(house.id))
            .count();
        assert_eq!(parts, 7);
    }

    drop(client);
    std::fs::remove_dir_all(&root).expect("cleanup");
}
