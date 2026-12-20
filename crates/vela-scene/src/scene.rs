use crate::components::{CameraComponent, Component, ComponentKind, Transform};
use crate::environment::WorldEnvironment;
use crate::instances::SceneInstance;
use glam::Mat4;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use vela_core::{EntityId, project::write_json_atomic};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// The number of entities that are named as changed before the list is dropped.
///
/// The list of the changed entities is a convenience for the tools that keep a
/// cache of the scene. It must not grow without end, so when it is full the
/// list is emptied and the tools are told to look at every entity.
pub const MAX_CHANGED_ENTITIES: usize = 8_192;

/// The entities of a scene whose contents changed since the tools looked.
#[derive(Clone, Debug, Default)]
pub struct ChangedEntities {
    /// Whether every entity has to be looked at again.
    pub all: bool,
    /// The entities that changed.
    pub ids: std::collections::BTreeSet<EntityId>,
}

impl ChangedEntities {
    /// Whether nothing changed at all.
    pub fn is_empty(&self) -> bool {
        !self.all && self.ids.is_empty()
    }
}

/// The number that tells the scenes apart.
static SCENE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A number for a scene that has never been seen before.
fn next_scene_id() -> u64 {
    SCENE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The number of a scene that is read from a file.
///
/// Every scene that is read gets its own number, so a cache of one scene can
/// never be used for another one.
fn default_scene_id() -> u64 {
    next_scene_id()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityRecord {
    pub id: EntityId,
    pub name: String,
    pub parent: Option<EntityId>,
    pub visible: bool,
    pub locked: bool,
    pub components: BTreeMap<ComponentKind, Component>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub schema_version: u32,
    pub name: String,
    /// The entities of the scene.
    ///
    /// The records are held behind a shared pointer, so a copy of a scene only
    /// copies the table and not the records themselves. The editor keeps a history
    /// of up to sixty four copies of the scene, one for every step of the undo:
    /// a forest scene has 113,703 entities, and copying every record of every copy
    /// took 193 milliseconds and hundreds of megabytes a step. With the shared
    /// records a copy only takes a few milliseconds, and only the records that are
    /// really changed are copied.
    pub entities: BTreeMap<EntityId, Arc<EntityRecord>>,
    pub next_entity_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<WorldEnvironment>,
    /// The equirectangular HDR image of the sky when its mode is `Hdri`
    /// (project-relative). Kept beside the environment rather than inside
    /// it: the environment is `Copy` and passed around by value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_hdri: Option<String>,
    /// The other scenes merged into this one when it is played.
    ///
    /// Editing keeps the links; [`crate::expand_instances`] bakes them into
    /// entities at play time, so the editor never sees the merged copy and
    /// the file keeps its references.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<SceneInstance>,
    /// A number that changes whenever the hierarchy of the scene changes.
    ///
    /// The editor keeps an index of the tree so it does not have to walk 113,703
    /// entities every frame. The index is rebuilt when this number changes, so it
    /// has to change whenever an entity is created, deleted or moved. It is not
    /// written to the scene file: it is only a hint for the tools that read it.
    #[serde(default, skip_serializing)]
    pub hierarchy_revision: u64,
    /// A number that tells this scene apart from every other one.
    ///
    /// Two scenes that were loaded from different files never share one, so a
    /// cache that belongs to one of them can never be used for the other. A copy
    /// of a scene keeps the number, because it is the same scene.
    #[serde(default = "default_scene_id", skip_serializing)]
    pub scene_id: u64,
    /// A number that changes whenever the contents of an entity change.
    ///
    /// The editor keeps a cache of the world-space bounds of the meshes of the
    /// scene, so it does not have to walk 113,703 entities every frame. The cache
    /// holds the bounds of the meshes in the world, and a mesh moves when its
    /// transform changes, so the number has to change when a transform, a mesh or
    /// a material is changed. It is not written to the scene file: it is only a
    /// hint for the tools that read it.
    #[serde(default, skip_serializing)]
    pub content_revision: u64,
    /// The entities whose contents changed since the last time the tools looked.
    ///
    /// The number of the contents is enough to know that something changed, but
    /// not what changed. A tool that keeps a cache of the world-space bounds of
    /// the meshes only has to rebuild the bounds of the entities that are named
    /// here. The set is empty when nothing changed.
    #[serde(default, skip_serializing)]
    pub changed_entities: std::collections::BTreeSet<EntityId>,
    /// Whether every entity has to be looked at again.
    ///
    /// The set of the changed entities is kept small so a tool can walk it. A
    /// long run that writes to many entities would fill it, so it is emptied and
    /// this flag is raised instead: a tool then has to look at every entity.
    #[serde(default, skip_serializing)]
    pub changed_all: bool,
    /// Extension fields written by other tools are retained when CUBES saves the scene.
    #[serde(flatten, default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum SceneError {
    #[error("entity {0} does not exist")]
    MissingEntity(EntityId),
    #[error("parenting {child} to {parent} would create a hierarchy cycle")]
    HierarchyCycle { child: EntityId, parent: EntityId },
    #[error("scene schema version {found} is newer than supported version {supported}")]
    UnsupportedSchemaVersion { found: u32, supported: u32 },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("binary scene error: {0}")]
    Binary(String),
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            name: "Main Scene".to_owned(),
            entities: BTreeMap::new(),
            next_entity_id: 1,
            environment: Some(WorldEnvironment::default()),
            sky_hdri: None,
            instances: Vec::new(),
            hierarchy_revision: 0,
            scene_id: next_scene_id(),
            content_revision: 0,
            changed_entities: std::collections::BTreeSet::new(),
            changed_all: false,
            extensions: BTreeMap::new(),
        }
    }
}

impl Scene {
    /// Creates a small, valid starter scene used by new projects and tutorials.
    pub fn starter_scene() -> Self {
        let mut scene = Self::default();

        let camera = scene.create_entity("Main Camera");
        if let Ok(entity) = scene.entity_mut(camera) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(0.0, 2.5, 7.0),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Camera,
                Component::Camera(crate::components::CameraComponent {
                    controller: crate::components::CameraControllerMode::FirstPerson,
                    ..crate::components::CameraComponent::default()
                }),
            );
        }

        let light = scene.create_entity("Sun");
        if let Ok(entity) = scene.entity_mut(light) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(4.0, 8.0, 3.0),
                    rotation: glam::Quat::from_rotation_arc(
                        glam::Vec3::NEG_Z,
                        glam::Vec3::new(-4.0, -8.0, -3.0).normalize(),
                    ),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Light,
                Component::Light(crate::components::LightComponent::default()),
            );
        }

        let cube = scene.create_entity("Player Cube");
        if let Ok(entity) = scene.entity_mut(cube) {
            entity.components.insert(
                ComponentKind::Mesh,
                Component::Mesh(crate::components::MeshComponent::default()),
            );
            entity.components.insert(
                ComponentKind::Material,
                Component::Material(crate::components::MaterialComponent {
                    base_color: [0.18, 0.62, 0.92, 1.0],
                    metallic: 0.05,
                    roughness: 0.42,
                    emissive: [0.0; 3],
                    base_color_texture: None,
                    ..crate::components::MaterialComponent::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Physics,
                Component::Physics(crate::components::PhysicsComponent::default()),
            );
        }

        let ground = scene.create_entity("Ground");
        if let Ok(entity) = scene.entity_mut(ground) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: glam::Vec3::new(0.0, -1.0, 0.0),
                    scale: glam::Vec3::new(4.0, 0.1, 4.0),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Mesh,
                Component::Mesh(crate::components::MeshComponent {
                    primitive: crate::components::PrimitiveKind::Plane,
                    ..crate::components::MeshComponent::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Material,
                Component::Material(crate::components::MaterialComponent {
                    base_color: [0.16, 0.19, 0.23, 1.0],
                    metallic: 0.0,
                    roughness: 0.9,
                    emissive: [0.0; 3],
                    base_color_texture: None,
                    ..crate::components::MaterialComponent::default()
                }),
            );
        }

        scene
    }

    /// Returns the authored environment, or the legacy camera-background fallback for old scenes.
    pub fn effective_environment(&self) -> WorldEnvironment {
        self.environment.unwrap_or_else(|| {
            let background = self
                .entities
                .values()
                .find_map(
                    |entity| match entity.components.get(&ComponentKind::Camera) {
                        Some(Component::Camera(camera)) => Some(camera.clear_color),
                        _ => None,
                    },
                )
                .unwrap_or(CameraComponent::default().clear_color);
            WorldEnvironment::legacy(background)
        })
    }

    /// Converts a legacy scene to an explicit environment while preserving its current look.
    pub fn ensure_environment(&mut self) -> WorldEnvironment {
        if self.environment.is_none() {
            let fallback = self.effective_environment();
            self.environment = Some(fallback);
        }
        self.environment.expect("environment was created")
    }

    pub fn environment_mut(&mut self) -> &mut WorldEnvironment {
        self.ensure_environment();
        self.environment.as_mut().expect("environment was created")
    }

    /// The entities whose contents changed since the last time this was called.
    ///
    /// The set is emptied by the call, so a tool that keeps a cache of the scene
    /// asks for it once per frame and rebuilds only the parts that changed.
    pub fn take_changed_entities(&mut self) -> ChangedEntities {
        ChangedEntities {
            all: std::mem::take(&mut self.changed_all),
            ids: std::mem::take(&mut self.changed_entities),
        }
    }

    /// Records that the contents of an entity changed.
    ///
    /// The set of the changed entities is kept small so a tool can walk it. When
    /// it grows past its limit the set is emptied and the flag that says every
    /// entity has to be looked at again is raised, so a long run cannot make the
    /// scene grow without end.
    fn mark_changed(&mut self, id: EntityId) {
        if self.changed_all {
            return;
        }
        if self.changed_entities.len() >= MAX_CHANGED_ENTITIES {
            self.changed_entities.clear();
            self.changed_all = true;
            return;
        }
        self.changed_entities.insert(id);
    }

    pub fn create_entity(&mut self, name: impl Into<String>) -> EntityId {
        let id = EntityId(self.next_entity_id);
        self.next_entity_id += 1;
        self.entities.insert(
            id,
            Arc::new(EntityRecord {
                id,
                name: name.into(),
                parent: None,
                visible: true,
                locked: false,
                components: BTreeMap::from([(
                    ComponentKind::Transform,
                    Component::Transform(Transform::default()),
                )]),
            }),
        );
        self.hierarchy_revision += 1;
        self.content_revision += 1;
        self.mark_changed(id);
        id
    }

    pub fn create_entity_with_parent(
        &mut self,
        name: impl Into<String>,
        parent: EntityId,
    ) -> Result<EntityId, SceneError> {
        if !self.entities.contains_key(&parent) {
            return Err(SceneError::MissingEntity(parent));
        }
        let id = self.create_entity(name);
        self.set_parent(id, Some(parent))?;
        Ok(id)
    }

    pub fn delete_entity(&mut self, id: EntityId) -> Result<(), SceneError> {
        if !self.entities.contains_key(&id) {
            return Err(SceneError::MissingEntity(id));
        }
        let children: Vec<_> = self
            .entities
            .values()
            .filter(|entity| entity.parent == Some(id))
            .map(|entity| entity.id)
            .collect();
        for child in children {
            self.delete_entity(child)?;
        }
        self.entities.remove(&id);
        self.hierarchy_revision += 1;
        self.content_revision += 1;
        self.mark_changed(id);
        Ok(())
    }

    pub fn entity(&self, id: EntityId) -> Result<&EntityRecord, SceneError> {
        self.entities
            .get(&id)
            .map(|record| record.as_ref())
            .ok_or(SceneError::MissingEntity(id))
    }

    pub fn entity_mut(&mut self, id: EntityId) -> Result<&mut EntityRecord, SceneError> {
        if !self.entities.contains_key(&id) {
            return Err(SceneError::MissingEntity(id));
        }
        // The record is about to change. The caches of the tools that read the
        // scene have to know about it.
        self.content_revision += 1;
        self.mark_changed(id);
        // The record is only copied when another copy of the scene holds it, so the
        // history of the editor keeps the old value of the record.
        let record = self
            .entities
            .get_mut(&id)
            .ok_or(SceneError::MissingEntity(id))?;
        Ok(Arc::make_mut(record))
    }

    pub fn add_component(&mut self, id: EntityId, component: Component) -> Result<(), SceneError> {
        let entity = self.entity_mut(id)?;
        entity.components.insert(component.kind(), component);
        Ok(())
    }

    pub fn remove_component(
        &mut self,
        id: EntityId,
        kind: ComponentKind,
    ) -> Result<(), SceneError> {
        if kind == ComponentKind::Transform {
            return Ok(());
        }
        let entity = self.entity_mut(id)?;
        entity.components.remove(&kind);
        Ok(())
    }

    pub fn component(&self, id: EntityId, kind: ComponentKind) -> Result<&Component, SceneError> {
        self.entity(id)?
            .components
            .get(&kind)
            .ok_or(SceneError::MissingEntity(id))
    }

    pub fn component_mut(
        &mut self,
        id: EntityId,
        kind: ComponentKind,
    ) -> Result<&mut Component, SceneError> {
        self.entity_mut(id)?
            .components
            .get_mut(&kind)
            .ok_or(SceneError::MissingEntity(id))
    }

    pub fn set_parent(&mut self, id: EntityId, parent: Option<EntityId>) -> Result<(), SceneError> {
        self.can_set_parent(id, parent)?;
        if self.entity(id)?.parent != parent {
            self.entity_mut(id)?.parent = parent;
            self.hierarchy_revision += 1;
        }
        Ok(())
    }

    /// Validates a single parent change without mutating the scene.
    pub fn can_set_parent(&self, id: EntityId, parent: Option<EntityId>) -> Result<(), SceneError> {
        if !self.entities.contains_key(&id) {
            return Err(SceneError::MissingEntity(id));
        }
        if let Some(parent) = parent {
            if !self.entities.contains_key(&parent) {
                return Err(SceneError::MissingEntity(parent));
            }
            if parent == id || self.is_descendant(parent, id) {
                return Err(SceneError::HierarchyCycle { child: id, parent });
            }
        }
        Ok(())
    }

    /// Applies several parent changes atomically. Every child and parent is validated before any
    /// write, including cycles that only appear when the changes are combined (A→B and B→A).
    pub fn reparent_many(
        &mut self,
        changes: &[(EntityId, Option<EntityId>)],
    ) -> Result<(), SceneError> {
        self.can_reparent_many(changes)?;
        let mut moved = false;
        for &(id, parent) in changes {
            if self.entity(id)?.parent != parent {
                self.entity_mut(id)?.parent = parent;
                moved = true;
            }
        }
        if moved {
            self.hierarchy_revision += 1;
        }
        Ok(())
    }

    /// Validates a batch of parent changes without mutating the scene. Call this before taking an
    /// undo checkpoint so a rejected operation never enters history.
    pub fn can_reparent_many(
        &self,
        changes: &[(EntityId, Option<EntityId>)],
    ) -> Result<(), SceneError> {
        for &(id, parent) in changes {
            if !self.entities.contains_key(&id) {
                return Err(SceneError::MissingEntity(id));
            }
            if let Some(parent) = parent
                && !self.entities.contains_key(&parent)
            {
                return Err(SceneError::MissingEntity(parent));
            }
        }

        let effective_parent = |id: EntityId| -> Option<EntityId> {
            changes
                .iter()
                .find(|(child, _)| *child == id)
                .map(|(_, parent)| *parent)
                .unwrap_or_else(|| self.entities.get(&id).and_then(|entity| entity.parent))
        };

        for &(id, _) in changes {
            let mut current = effective_parent(id);
            let mut steps = 0;
            while let Some(parent) = current {
                if parent == id {
                    return Err(SceneError::HierarchyCycle { child: id, parent });
                }
                // A scene loaded from older data could already be cyclic; never spin forever.
                steps += 1;
                if steps > self.entities.len() {
                    break;
                }
                current = effective_parent(parent);
            }
        }
        Ok(())
    }

    /// Returns true when `candidate` is a descendant of `ancestor` in the current hierarchy.
    pub fn is_descendant(&self, candidate: EntityId, ancestor: EntityId) -> bool {
        let mut current = Some(candidate);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.entities.get(&id).and_then(|entity| entity.parent);
        }
        false
    }

    pub fn world_transform(&self, id: EntityId) -> Result<Mat4, SceneError> {
        let entity = self.entity(id)?;
        let local = entity
            .components
            .get(&ComponentKind::Transform)
            .and_then(|component| match component {
                Component::Transform(transform) => Some(transform.local_matrix()),
                _ => None,
            })
            .unwrap_or_else(|| Transform::default().local_matrix());
        let parent = entity.parent;
        match parent {
            Some(parent) => Ok(self.world_transform(parent)? * local),
            None => Ok(local),
        }
    }

    pub fn roots(&self) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|entity| entity.parent.is_none())
            .map(|entity| entity.id)
            .collect()
    }

    /// Writes the scene as JSON.
    ///
    /// The container follows the path: `gz` writes gzip, `velab` writes the
    /// compact binary format ([`crate::binary`]). [`Scene::load`] detects
    /// each from its magic bytes, so either form loads the same way.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), SceneError> {
        let path = path.as_ref();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension == "gz" {
            use std::io::Write as _;
            let json = serde_json::to_vec_pretty(self)?;
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(&json)?;
            let compressed = encoder.finish()?;
            vela_core::project::write_bytes_atomic(path, &compressed).map_err(project_error)
        } else if extension == "velab" {
            let value = serde_json::to_value(self)?;
            vela_core::project::write_bytes_atomic(path, &crate::binary::encode(&value))
                .map_err(project_error)
        } else {
            write_json_atomic(path, self).map_err(project_error)
        }
    }

    /// Reads a scene written by [`Scene::save`], plain or gzip-compressed.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, SceneError> {
        let file = std::fs::File::open(path)?;
        Self::load_reader(std::io::BufReader::new(file))
    }

    /// Reads a scene from any reader, plain or gzip-compressed.
    ///
    /// The whole file is never held twice: the JSON parser reads straight
    /// from the (decompressed) stream.
    pub fn load_reader(reader: impl std::io::Read) -> Result<Self, SceneError> {
        Self::load_streaming(reader, |_| {})
    }

    /// Reads a scene from any reader, handing every entity record to
    /// `on_entity` as it is parsed - the rest of the file has not been read
    /// yet. The container (plain JSON or gzip, by magic bytes) is the same
    /// as [`Scene::load`]'s.
    ///
    /// This is the part-by-part path: a host can show progress or build its
    /// own index per entity instead of waiting for one blocking parse of the
    /// whole document.
    pub fn load_streaming(
        reader: impl std::io::Read,
        on_entity: impl FnMut(&EntityRecord),
    ) -> Result<Self, SceneError> {
        use serde::de::DeserializeSeed as _;
        let mut reader = std::io::BufReader::new(reader);
        // The container's magic: gzip (0x1f 0x8b) or the binary format
        // (`VELAB1`). The extension is not trusted, the container is.
        let mut magic = [0_u8; 6];
        let read = read_up_to(&mut reader, &mut magic)?;
        let scene: Self = if read >= 2 && magic[..2] == [0x1f, 0x8b] {
            let prefixed =
                std::io::Read::chain(std::io::Cursor::new(magic[..read].to_vec()), reader);
            let decoder = flate2::read::GzDecoder::new(prefixed);
            let mut deserializer =
                serde_json::Deserializer::from_reader(std::io::BufReader::new(decoder));
            StreamedSceneSeed { on_entity }.deserialize(&mut deserializer)?
        } else if read == magic.len() && magic == *crate::binary::MAGIC {
            // The binary container decodes whole; its entities still stream
            // through the callback as the value deserializes.
            use std::io::Read as _;
            let mut container = magic.to_vec();
            reader.read_to_end(&mut container)?;
            let value = crate::binary::decode(&container)
                .map_err(|error| SceneError::Binary(error.to_string()))?;
            StreamedSceneSeed { on_entity }.deserialize(value)?
        } else {
            let prefixed =
                std::io::Read::chain(std::io::Cursor::new(magic[..read].to_vec()), reader);
            let mut deserializer =
                serde_json::Deserializer::from_reader(std::io::BufReader::new(prefixed));
            StreamedSceneSeed { on_entity }.deserialize(&mut deserializer)?
        };
        if scene.schema_version > CURRENT_SCHEMA_VERSION {
            return Err(SceneError::UnsupportedSchemaVersion {
                found: scene.schema_version,
                supported: CURRENT_SCHEMA_VERSION,
            });
        }
        Ok(scene)
    }
}

/// Fills as much of `buffer` as the reader gives before it ends.
fn read_up_to(reader: &mut impl std::io::Read, buffer: &mut [u8]) -> Result<usize, std::io::Error> {
    let mut filled = 0;
    while filled < buffer.len() {
        let read = reader.read(&mut buffer[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

/// The seed that builds a [`Scene`] field by field while streaming its
/// entities.
///
/// Written out rather than derived so the entities map can be handed to the
/// callback record by record; every other field keeps its serialized name
/// and default, exactly as the derived `Deserialize` had them.
struct StreamedSceneSeed<F> {
    on_entity: F,
}

impl<'de, F: FnMut(&EntityRecord)> serde::de::DeserializeSeed<'de> for StreamedSceneSeed<F> {
    type Value = Scene;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(StreamedSceneVisitor {
            on_entity: self.on_entity,
        })
    }
}

struct StreamedSceneVisitor<F> {
    on_entity: F,
}

impl<'de, F: FnMut(&EntityRecord)> serde::de::Visitor<'de> for StreamedSceneVisitor<F> {
    type Value = Scene;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a scene document")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Scene, A::Error> {
        use serde::de::Error as _;
        let StreamedSceneVisitor { mut on_entity } = self;
        let mut schema_version = None;
        let mut name = None;
        let mut entities = None;
        let mut next_entity_id = None;
        let mut environment = None;
        let mut sky_hdri = None;
        let mut instances = Vec::new();
        let mut extensions = BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "schemaVersion" => schema_version = Some(map.next_value()?),
                "name" => name = Some(map.next_value()?),
                "entities" => {
                    entities = Some(map.next_value_seed(StreamedEntitiesSeed {
                        on_entity: &mut on_entity,
                    })?)
                }
                "nextEntityId" => next_entity_id = Some(map.next_value()?),
                "environment" => environment = Some(map.next_value()?),
                "skyHdri" => sky_hdri = Some(map.next_value()?),
                "instances" => instances = map.next_value()?,
                other => {
                    let value: serde_json::Value = map.next_value()?;
                    extensions.insert(other.to_owned(), value);
                }
            }
        }
        Ok(Scene {
            schema_version: schema_version
                .ok_or_else(|| A::Error::missing_field("schemaVersion"))?,
            name: name.ok_or_else(|| A::Error::missing_field("name"))?,
            entities: entities.ok_or_else(|| A::Error::missing_field("entities"))?,
            next_entity_id: next_entity_id
                .ok_or_else(|| A::Error::missing_field("nextEntityId"))?,
            // The serde defaults: an absent optional field is None.
            environment: environment.flatten(),
            sky_hdri: sky_hdri.flatten(),
            instances,
            extensions,
            // The fields the derived form never reads back.
            hierarchy_revision: 0,
            scene_id: default_scene_id(),
            content_revision: 0,
            changed_entities: std::collections::BTreeSet::new(),
            changed_all: false,
        })
    }
}

/// The seed for the entities map: parses one record, hands it to the
/// callback, then stores it.
struct StreamedEntitiesSeed<'a, F> {
    on_entity: &'a mut F,
}

impl<'de, F: FnMut(&EntityRecord)> serde::de::DeserializeSeed<'de> for StreamedEntitiesSeed<'_, F> {
    type Value = BTreeMap<EntityId, Arc<EntityRecord>>;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(StreamedEntitiesVisitor {
            on_entity: self.on_entity,
        })
    }
}

struct StreamedEntitiesVisitor<'a, F> {
    on_entity: &'a mut F,
}

impl<'de, F: FnMut(&EntityRecord)> serde::de::Visitor<'de> for StreamedEntitiesVisitor<'_, F> {
    type Value = BTreeMap<EntityId, Arc<EntityRecord>>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the entities of a scene")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entities = BTreeMap::new();
        while let Some(id) = map.next_key::<EntityId>()? {
            let record: EntityRecord = map.next_value()?;
            (self.on_entity)(&record);
            entities.insert(id, Arc::new(record));
        }
        Ok(entities)
    }
}

/// Maps a project-level error onto the scene's own.
fn project_error(error: vela_core::Error) -> SceneError {
    match error {
        vela_core::Error::Io { source, .. } => SceneError::Io(source),
        vela_core::Error::Serialization(error) => SceneError::Serialization(error),
        other => SceneError::Io(std::io::Error::other(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_of_a_scene_keeps_the_old_values() {
        // The editor keeps a history of copies of the scene. The records are held
        // behind a shared pointer, so a copy only shares them until one of the two
        // scenes really changes a record. The copy must not see that change.
        let mut scene = Scene::default();
        let id = scene.create_entity("First");
        let copy = scene.clone();

        scene.entity_mut(id).unwrap().name = "Second".to_owned();
        scene.component_mut(id, ComponentKind::Transform).unwrap();
        scene.set_parent(id, None).unwrap();

        assert_eq!(scene.entity(id).unwrap().name, "Second");
        assert_eq!(copy.entity(id).unwrap().name, "First");
    }

    #[test]
    fn a_scene_that_is_written_and_read_again_keeps_its_format() {
        // The records are held behind a shared pointer, but the file of the scene
        // must look exactly as it did before.
        let mut scene = Scene::default();
        let id = scene.create_entity("First");
        scene
            .add_component(id, Component::Transform(Transform::default()))
            .unwrap();
        let json = serde_json::to_string(&scene).unwrap();
        assert!(!json.contains("Arc"));
        let loaded: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.entities.len(), 1);
        assert_eq!(loaded.entity(id).unwrap().name, "First");
    }

    #[test]
    fn hierarchy_cycle_is_rejected() {
        let mut scene = Scene::default();
        let parent = scene.create_entity("Parent");
        let child = scene.create_entity_with_parent("Child", parent).unwrap();
        assert!(matches!(
            scene.set_parent(parent, Some(child)),
            Err(SceneError::HierarchyCycle { .. })
        ));
    }

    #[test]
    fn parent_validation_rejects_unknown_and_cyclic_parents() {
        let mut scene = Scene::default();
        let parent = scene.create_entity("Parent");
        let child = scene.create_entity_with_parent("Child", parent).unwrap();
        let unknown = EntityId(9999);

        assert!(matches!(
            scene.can_set_parent(child, Some(unknown)),
            Err(SceneError::MissingEntity(_))
        ));
        assert!(matches!(
            scene.can_set_parent(parent, Some(child)),
            Err(SceneError::HierarchyCycle { .. })
        ));
        assert!(scene.can_set_parent(child, None).is_ok());
        assert!(scene.is_descendant(child, parent));
    }

    #[test]
    fn reparent_many_rejects_batch_cycles_atomically() {
        let mut scene = Scene::default();
        let a = scene.create_entity("A");
        let b = scene.create_entity("B");
        scene.set_parent(b, Some(a)).unwrap();

        assert!(matches!(
            scene.reparent_many(&[(a, Some(b)), (b, Some(a))]),
            Err(SceneError::HierarchyCycle { .. })
        ));
        assert_eq!(scene.entity(a).unwrap().parent, None);
        assert_eq!(scene.entity(b).unwrap().parent, Some(a));
    }

    #[test]
    fn reparent_many_is_atomic_when_one_change_is_invalid() {
        let mut scene = Scene::default();
        let a = scene.create_entity("A");
        let b = scene.create_entity("B");
        let valid = scene.create_entity("Valid");

        assert!(matches!(
            scene.reparent_many(&[(valid, Some(a)), (b, Some(EntityId(9999)))]),
            Err(SceneError::MissingEntity(_))
        ));
        assert_eq!(scene.entity(valid).unwrap().parent, None);
        assert_eq!(scene.entity(b).unwrap().parent, None);
    }

    #[test]
    fn reparent_many_applies_all_changes() {
        let mut scene = Scene::default();
        let a = scene.create_entity("A");
        let b = scene.create_entity("B");
        let child = scene.create_entity("Child");
        scene
            .reparent_many(&[(child, Some(a)), (b, Some(a))])
            .unwrap();
        assert_eq!(scene.entity(child).unwrap().parent, Some(a));
        assert_eq!(scene.entity(b).unwrap().parent, Some(a));
        assert!(scene.is_descendant(child, a));
    }

    #[test]
    fn deleting_parent_deletes_children() {
        let mut scene = Scene::default();
        let parent = scene.create_entity("Parent");
        let child = scene.create_entity_with_parent("Child", parent).unwrap();
        scene.delete_entity(parent).unwrap();
        assert!(scene.entity(child).is_err());
    }

    #[test]
    fn starter_scene_persists_a_default_environment() {
        let scene = Scene::starter_scene();
        assert!(scene.environment.is_some());
        let camera = scene
            .entities
            .values()
            .find_map(
                |entity| match entity.components.get(&ComponentKind::Camera) {
                    Some(Component::Camera(camera)) => Some(*camera),
                    _ => None,
                },
            )
            .unwrap();
        assert_eq!(
            camera.controller,
            crate::components::CameraControllerMode::FirstPerson
        );
        let json = serde_json::to_string(&scene).unwrap();
        assert!(json.contains("\"environment\""));
        let loaded: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.environment, scene.environment);
    }

    #[test]
    fn future_scene_versions_are_rejected_without_modifying_the_file() {
        let path = std::env::temp_dir().join(format!(
            "vela-future-scene-{}-{}.velascene",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schemaVersion": CURRENT_SCHEMA_VERSION + 1,
            "name": "Future",
            "entities": {},
            "nextEntityId": 1
        }))
        .unwrap();
        std::fs::write(&path, &bytes).unwrap();

        assert!(matches!(
            Scene::load(&path),
            Err(SceneError::UnsupportedSchemaVersion { .. })
        ));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_hints_of_the_tools_are_not_written_to_the_scene_file() {
        // The revision and the identity of the scene are hints for the tools that
        // read the file. They must not change the format of the file.
        let mut scene = Scene::default();
        scene.create_entity("A");
        scene.create_entity("B");
        let json = serde_json::to_string(&scene).unwrap();
        assert!(!json.contains("hierarchyRevision"));
        assert!(!json.contains("sceneId"));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(value.get("hierarchyRevision").is_none());
        assert!(value.get("sceneId").is_none());
    }

    #[test]
    fn every_scene_has_its_own_identity() {
        let first = Scene::default();
        let second = Scene::default();
        assert_ne!(first.scene_id, second.scene_id);
        // A copy is the same scene.
        assert_eq!(first.clone().scene_id, first.scene_id);
        // A scene that is read from a file gets its own identity as well.
        let loaded: Scene = serde_json::from_str(&serde_json::to_string(&first).unwrap()).unwrap();
        assert_ne!(loaded.scene_id, first.scene_id);
    }

    #[test]
    fn the_content_revision_changes_when_an_entity_changes() {
        // The editor keeps a cache of the world-space bounds of the meshes of the
        // scene. The cache has to be thrown away when a mesh moves or a material
        // changes, so the number has to change for every change of an entity.
        let mut scene = Scene::default();
        let id = scene.create_entity("First");
        let revision = scene.content_revision;

        // A change of a transform is a change of the contents.
        if let Ok(Component::Transform(transform)) =
            scene.component_mut(id, ComponentKind::Transform)
        {
            transform.translation = glam::Vec3::new(1.0, 2.0, 3.0);
        }
        assert!(scene.content_revision > revision);

        // So is a change of a material.
        let revision = scene.content_revision;
        scene
            .add_component(
                id,
                Component::Material(crate::components::MaterialComponent::default()),
            )
            .unwrap();
        assert!(scene.content_revision > revision);

        // A copy of the scene keeps the number, because it is the same scene.
        let copy = scene.clone();
        assert_eq!(copy.content_revision, scene.content_revision);

        // The number is not written to the scene file.
        let json = serde_json::to_string(&scene).unwrap();
        assert!(!json.contains("contentRevision"));
    }

    #[test]
    fn the_changed_entities_are_the_ones_that_were_written_to() {
        // The editor keeps a cache of the world-space bounds of the meshes of the
        // scene. It rebuilds the bounds of the entities that changed, so it has to
        // know which ones they are.
        let mut scene = Scene::default();
        let first = scene.create_entity("First");
        let second = scene.create_entity("Second");
        // The entities that were created are already named as changed.
        assert!(scene.changed_entities.contains(&first));
        assert!(scene.changed_entities.contains(&second));

        // Reading the list empties it.
        let changed = scene.take_changed_entities();
        assert!(changed.ids.contains(&first));
        assert!(changed.ids.contains(&second));
        assert!(!changed.all);
        assert!(scene.changed_entities.is_empty());

        // A write names the entity that was written to.
        if let Ok(Component::Transform(transform)) =
            scene.component_mut(first, ComponentKind::Transform)
        {
            transform.translation = glam::Vec3::new(1.0, 2.0, 3.0);
        }
        let changed = scene.take_changed_entities();
        assert_eq!(changed.ids, [first].into_iter().collect());
        assert!(scene.changed_entities.is_empty());

        // A deleted entity is named as well, so the tools can drop it from their
        // caches.
        scene.delete_entity(second).unwrap();
        let changed = scene.take_changed_entities();
        assert!(changed.ids.contains(&second));
    }

    #[test]
    fn the_list_of_the_changed_entities_does_not_grow_without_end() {
        // A long run that writes to many entities would fill the list. When it is
        // full the list is emptied and the tools are told to look at everything.
        let mut scene = Scene::default();
        let mut ids = Vec::new();
        for _ in 0..(MAX_CHANGED_ENTITIES + 10) {
            ids.push(scene.create_entity("Entity"));
        }
        assert!(scene.changed_all);
        assert!(scene.changed_entities.len() <= MAX_CHANGED_ENTITIES);

        let changed = scene.take_changed_entities();
        assert!(changed.all);
        assert!(scene.changed_entities.is_empty());
        assert!(!scene.changed_all);
    }

    #[test]
    fn the_revision_changes_only_when_the_hierarchy_changes() {
        let mut scene = Scene::default();
        let parent = scene.create_entity("Parent");
        let child = scene.create_entity_with_parent("Child", parent).unwrap();
        let revision = scene.hierarchy_revision;

        // A change of a component is not a change of the hierarchy.
        scene
            .add_component(
                child,
                Component::Script(crate::ScriptComponent {
                    path: "player.lua".to_owned(),
                    enabled: true,
                }),
            )
            .unwrap();
        assert_eq!(scene.hierarchy_revision, revision);

        // Moving a node is.
        scene.set_parent(child, None).unwrap();
        assert!(scene.hierarchy_revision > revision);

        // Moving it to the same place again is not.
        let revision = scene.hierarchy_revision;
        scene.set_parent(child, None).unwrap();
        assert_eq!(scene.hierarchy_revision, revision);

        // Creating and deleting a node are.
        let node = scene.create_entity("Node");
        let revision = scene.hierarchy_revision;
        scene.delete_entity(node).unwrap();
        assert!(scene.hierarchy_revision > revision);
    }

    #[test]
    fn a_gzipped_scene_round_trips_and_is_smaller() {
        let mut scene = Scene::default();
        for index in 0..50 {
            scene.create_entity(format!("Entity {index}"));
        }
        let root = std::env::temp_dir().join(format!(
            "vela-scene-gzip-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let plain = root.join("main.velascene");
        let compressed = root.join("main.velascene.gz");
        scene.save(&plain).unwrap();
        scene.save(&compressed).unwrap();

        let bytes = std::fs::read(&compressed).unwrap();
        assert!(bytes.starts_with(&[0x1f, 0x8b]), "a real gzip container");
        assert!(
            bytes.len() < std::fs::metadata(&plain).unwrap().len() as usize,
            "compressed {} vs plain",
            bytes.len()
        );
        let loaded = Scene::load(&compressed).unwrap();
        assert_eq!(loaded.entities.len(), scene.entities.len());
        assert_eq!(loaded.name, scene.name);
        // The plain form still loads, and the extension is not what counts:
        // a gzip container named .velascene loads too.
        assert_eq!(Scene::load(&plain).unwrap().entities.len(), 50);
        let disguised = root.join("disguised.velascene");
        std::fs::copy(&compressed, &disguised).unwrap();
        assert_eq!(Scene::load(&disguised).unwrap().entities.len(), 50);
        // A truncated container is an error, not a panic.
        std::fs::write(&compressed, [0x1f, 0x8b, 0x00]).unwrap();
        assert!(Scene::load(&compressed).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_binary_scene_round_trips_and_is_smaller() {
        let mut scene = Scene::default();
        for index in 0..40 {
            scene.create_entity(format!("Entity {index}"));
        }
        let root = std::env::temp_dir().join(format!(
            "vela-scene-binary-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let json_path = root.join("main.velascene");
        let binary_path = root.join("main.velab");
        scene.save(&json_path).unwrap();
        scene.save(&binary_path).unwrap();

        let json_size = std::fs::metadata(&json_path).unwrap().len();
        let binary_size = std::fs::metadata(&binary_path).unwrap().len();
        eprintln!("scene containers: JSON {json_size} bytes, binary {binary_size} bytes");
        assert!(
            binary_size < json_size,
            "binary {binary_size} vs json {json_size}"
        );
        // Loading streams the entities through the callback.
        let mut seen = 0;
        let loaded =
            Scene::load_streaming(std::fs::File::open(&binary_path).unwrap(), |_| seen += 1)
                .unwrap();
        assert_eq!(seen, 40);
        assert_eq!(loaded.entities.len(), scene.entities.len());
        for (id, record) in &scene.entities {
            assert_eq!(loaded.entities[id].name, record.name);
        }
        // The container is detected by its magic, not its extension.
        let renamed = root.join("disguised.velascene");
        std::fs::copy(&binary_path, &renamed).unwrap();
        assert_eq!(Scene::load(&renamed).unwrap().entities.len(), 40);
        // A corrupt container is an error, not a panic.
        std::fs::write(&binary_path, b"VELAB1\xff").unwrap();
        assert!(Scene::load(&binary_path).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scenes_load_from_a_reader_in_both_containers() {
        let mut scene = Scene::default();
        scene.create_entity("From Reader");
        let json = serde_json::to_vec(&scene).unwrap();
        assert_eq!(
            Scene::load_reader(json.as_slice()).unwrap().entities.len(),
            1
        );

        use std::io::Write as _;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&json).unwrap();
        let compressed = encoder.finish().unwrap();
        assert_eq!(
            Scene::load_reader(compressed.as_slice())
                .unwrap()
                .entities
                .len(),
            1
        );

        // A future schema version is refused through the reader too.
        let mut value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        value["schemaVersion"] = serde_json::json!(CURRENT_SCHEMA_VERSION + 1);
        let future = serde_json::to_vec(&value).unwrap();
        assert!(matches!(
            Scene::load_reader(future.as_slice()),
            Err(SceneError::UnsupportedSchemaVersion { .. })
        ));
        // An empty stream is an error, not a panic.
        assert!(Scene::load_reader(&[][..]).is_err());
    }

    #[test]
    fn streaming_hands_each_entity_out_as_it_parses() {
        // Every field is non-default, so a field the streamed parser forgets
        // shows up as a difference from the plain parse.
        let mut scene = Scene {
            environment: Some(WorldEnvironment::legacy([0.2, 0.3, 0.4, 1.0])),
            sky_hdri: Some("assets/sky.hdr".to_owned()),
            ..Scene::default()
        };
        scene.instances.push(SceneInstance {
            scene: "scenes/child.velascene".to_owned(),
            offset: [1.0, 2.0, 3.0],
        });
        let mut ids = Vec::new();
        for index in 0..5 {
            ids.push(scene.create_entity(format!("Entity {index}")));
        }
        scene
            .extensions
            .insert("custom".to_owned(), serde_json::json!({"kept": true}));
        let json = serde_json::to_vec(&scene).unwrap();

        let mut seen = Vec::new();
        let streamed = Scene::load_streaming(json.as_slice(), |record| seen.push(record.id))
            .expect("the stream parses");
        // Every entity was handed out, in file order.
        assert_eq!(seen, ids);

        // And the streamed scene equals the plainly parsed one.
        let plain: Scene = serde_json::from_slice(&json).unwrap();
        assert_eq!(streamed.name, plain.name);
        assert_eq!(streamed.schema_version, plain.schema_version);
        assert_eq!(streamed.next_entity_id, plain.next_entity_id);
        assert_eq!(streamed.environment, plain.environment);
        assert_eq!(streamed.sky_hdri, plain.sky_hdri);
        assert_eq!(streamed.instances, plain.instances);
        assert_eq!(streamed.extensions, plain.extensions);
        assert_eq!(streamed.entities.len(), plain.entities.len());
        for (id, record) in &plain.entities {
            let read = &streamed.entities[id];
            assert_eq!(read.id, record.id);
            assert_eq!(read.name, record.name);
            assert_eq!(read.parent, record.parent);
            // Component has no PartialEq; compare its serialized form so
            // every field of every component is covered.
            assert_eq!(
                serde_json::to_value(&read.components).unwrap(),
                serde_json::to_value(&record.components).unwrap()
            );
        }
    }

    #[test]
    fn scene_extensions_are_preserved_on_save() {
        let path = std::env::temp_dir().join(format!(
            "vela-scene-extension-{}-{}.velascene",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schemaVersion": CURRENT_SCHEMA_VERSION,
            "name": "Extended",
            "entities": {},
            "nextEntityId": 1,
            "extension": { "enabled": true }
        }))
        .unwrap();
        std::fs::write(&path, bytes).unwrap();

        let scene = Scene::load(&path).unwrap();
        scene.save(&path).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["extension"]["enabled"], true);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn legacy_scene_uses_camera_background_until_environment_is_edited() {
        let mut legacy = Scene::starter_scene();
        legacy.environment = None;
        let json = serde_json::to_string(&legacy).unwrap();
        assert!(!json.contains("\"environment\""));

        let mut loaded: Scene = serde_json::from_str(&json).unwrap();
        assert!(loaded.environment.is_none());
        let effective = loaded.effective_environment();
        assert_eq!(
            effective.sky.solid_color,
            CameraComponent::default().clear_color[..3]
        );
        let ensured = loaded.ensure_environment();
        assert_eq!(ensured.sky.solid_color, effective.sky.solid_color);
        assert!(loaded.environment.is_some());
    }

    #[test]
    fn the_hdri_sky_path_round_trips_and_defaults_to_none() {
        let mut scene = Scene::default();
        assert_eq!(scene.sky_hdri, None);
        scene.sky_hdri = Some("assets/sky.hdr".to_owned());
        let json = serde_json::to_string(&scene).unwrap();
        let loaded: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.sky_hdri.as_deref(), Some("assets/sky.hdr"));
        // A scene written before the field existed loads with no path.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value.as_object_mut().unwrap().remove("skyHdri");
        let legacy: Scene = serde_json::from_value(value).unwrap();
        assert_eq!(legacy.sky_hdri, None);
        // The mode is part of the environment and has a stable number.
        assert_eq!(crate::SkyMode::Hdri.as_u32(), 4);
    }
}
