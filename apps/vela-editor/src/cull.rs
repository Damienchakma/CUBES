//! The spatial index of the editor's culling.
//!
//! The editor walks the bounds of every mesh of the scene to decide what to
//! draw. The forest has 113,703 of them, and testing all of them against the
//! camera on every frame cost a quarter of a millisecond and grew with the
//! scene. The runtime already keeps a grid of the meshes; this is the same
//! idea for the editor, with the two differences that the editor needs:
//!
//! * the reach follows the project's view distance (capped by the camera
//!   far plane), not the orbit zoom: zooming in never hid the rest of the
//!   scene, and objects used to vanish a short walk from the spawn camera
//!   at the default zoom (see `docs/reports/render-distance-investigation.md`), and
//! * the selected entities are always drawn, even when they are outside the
//!   reach, because the user has to be able to see what they picked.
//!
//! Every mesh is in one cell, the one that holds its middle. A mesh that lies
//! over the edge of a cell is therefore in one cell and not in two, and the
//! search does not have to tell the copies apart. The cell of a mesh is found
//! from its middle, so the search has to be one cell wider than the reach, to
//! catch the meshes whose bounds reach into the searched circle.

use std::collections::HashMap;

use glam::Vec3;

/// The side of one cell of the grid, in metres.
///
/// The same size as the grid of the runtime, so the two agree about what
/// "near" means.
pub const CELL_SIZE: f32 = 32.0;

/// The largest radius of a mesh that is kept in the grid, in metres.
///
/// A mesh that is wider than this is drawn from everywhere, like the ground
/// of the forest.
const WIDE_RADIUS: f32 = 16.0;

/// The reach of the index, in metres: the project's view distance, capped
/// by the camera far plane.
///
/// The orbit zoom deliberately does not appear here any more. It used to:
/// at the default zoom of 10 m the reach was 160 m, so anything further
/// than 160 m from the editor camera (the village Presence heads sit
/// ~250 m from the spawn) was culled in the editor while the runtime
/// showed it, and objects vanished from the viewport a short walk away.
/// Zoom now only moves the camera; visibility is the author's
/// `view_distance` setting, exactly as in the runtime. A non-finite or
/// non-positive value on either side falls back to the other, so a broken
/// camera never renders the scene empty.
pub fn editor_reach(camera_far: f32, view_distance: f32) -> f32 {
    let far = camera_far.is_finite() && camera_far > 0.0;
    let view = view_distance.is_finite() && view_distance > 0.0;
    match (far, view) {
        (true, true) => camera_far.min(view_distance),
        (true, false) => camera_far,
        (false, true) => view_distance,
        (false, false) => 0.0,
    }
}

/// The number of cells the search covers in each direction.
///
/// The search is centred on the cell of the camera, and the camera can be
/// anywhere inside its cell, so one cell is added to reach far enough. The
/// bounds of a mesh reach a little further than its middle, and the widest
/// mesh in the grid is `WIDE_RADIUS` metres across, so its radius is added as
/// well: a mesh whose bounds overlap the far edge of the reach has to be
/// found, or it would disappear while it is still in view.
pub fn cell_radius(reach: f32) -> i32 {
    ((reach + WIDE_RADIUS) / CELL_SIZE).ceil() as i32 + 1
}

/// The bounds of a mesh that is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CullCandidate {
    pub id: vela_core::EntityId,
    pub center: Vec3,
    pub radius: f32,
    pub is_grass: bool,
}

impl CullCandidate {
    /// The cell that holds the middle of the mesh.
    ///
    /// The height does not matter: the index is a grid on the ground.
    fn cell(&self) -> (i32, i32) {
        (
            (self.center.x / CELL_SIZE).floor() as i32,
            (self.center.z / CELL_SIZE).floor() as i32,
        )
    }

    /// Whether the bounds are too large to be put in a cell.
    ///
    /// The ground of the forest is a kilometre wide. It is drawn from
    /// everywhere, so it is tested on every frame instead. This is what the
    /// runtime does with its terrain.
    fn is_wide(&self) -> bool {
        self.radius > WIDE_RADIUS
    }
}

/// The cached world-space bounds of the meshes of the scene, with a grid over them.
///
/// The bounds are held in a list, so the cull test walks them without the cost
/// of a hash lookup. A second table says where the bounds of an entity are in
/// that list, so the bounds of one entity can be replaced without walking the
/// whole list. The grid says which cells hold which meshes, so the camera
/// only has to look at the cells around it.
#[derive(Default)]
pub struct CullCache {
    /// The scene the bounds belong to.
    pub epoch: u64,
    /// The bounds of the meshes. A place that has been taken out is empty.
    candidates: Vec<Option<CullCandidate>>,
    /// Where the bounds of an entity are in the list.
    index: HashMap<vela_core::EntityId, usize>,
    /// The cells of the grid: each one holds the places of the meshes in it.
    cells: HashMap<(i32, i32), Vec<usize>>,
    /// The places of the meshes whose bounds are too large for the grid.
    wide: Vec<usize>,
    /// Whether a place belongs to a selected entity.
    selected: Vec<bool>,
    /// The places that were marked as selected last.
    marked: Vec<usize>,
}

impl CullCache {
    /// A cache for a scene.
    pub fn new(epoch: u64) -> Self {
        Self {
            epoch,
            candidates: Vec::new(),
            index: HashMap::new(),
            cells: HashMap::new(),
            wide: Vec::new(),
            selected: Vec::new(),
            marked: Vec::new(),
        }
    }

    /// Puts the bounds of an entity in the cache, or replaces the ones it has.
    pub fn set(&mut self, candidate: CullCandidate) {
        // The old bounds have to leave the grid before the new ones enter it,
        // or the entity would be in two places at once.
        let existing = self.index.get(&candidate.id).copied();
        if let Some(slot) = existing
            && let Some(old) = self.candidates.get(slot).copied().flatten()
        {
            self.forget(slot, old);
        }
        match existing {
            Some(slot) => self.candidates[slot] = Some(candidate),
            None => {
                let slot = self.candidates.len();
                self.index.insert(candidate.id, slot);
                self.candidates.push(Some(candidate));
                self.selected.push(false);
            }
        }
        self.remember(candidate);
    }

    /// Takes the bounds of an entity out of the cache.
    pub fn remove(&mut self, id: vela_core::EntityId) {
        let Some(slot) = self.index.remove(&id) else {
            return;
        };
        if let Some(old) = self.candidates.get(slot).copied().flatten() {
            self.forget(slot, old);
        }
        // The place stays empty: the grid holds places and not meshes, and a
        // place that is given to another mesh would move the grid with it.
        self.candidates[slot] = None;
    }

    /// The bounds of the mesh in a place, if there is one.
    pub fn candidate(&self, slot: usize) -> Option<CullCandidate> {
        self.candidates.get(slot).copied().flatten()
    }

    /// The bounds of the mesh of an entity, if the cache has them.
    pub fn candidate_of(&self, id: vela_core::EntityId) -> Option<CullCandidate> {
        self.index.get(&id).and_then(|slot| self.candidate(*slot))
    }

    /// Whether the mesh in a place belongs to a selected entity.
    pub fn is_selected(&self, slot: usize) -> bool {
        self.selected.get(slot).copied().unwrap_or(false)
    }

    /// The number of meshes in the cache.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Marks the meshes of the entities that are selected.
    ///
    /// The marks of the last call are cleared first. Only a handful of
    /// entities are selected, so this touches a handful of places.
    pub fn set_selected(&mut self, ids: &[vela_core::EntityId]) {
        for slot in self.marked.drain(..) {
            if let Some(flag) = self.selected.get_mut(slot) {
                *flag = false;
            }
        }
        for id in ids {
            if let Some(slot) = self.index.get(id).copied() {
                self.selected[slot] = true;
                self.marked.push(slot);
            }
        }
    }

    /// The places of the meshes that are near the camera.
    ///
    /// The cells around the camera are visited from the middle outwards, so
    /// the meshes that are closest to the camera come first. The wide meshes
    /// are not in the grid and are drawn from everywhere.
    pub fn nearby_slots(&self, position: Vec3, reach: f32) -> NearbySlots<'_> {
        NearbySlots {
            cells: &self.cells,
            center: (
                (position.x / CELL_SIZE).floor() as i32,
                (position.z / CELL_SIZE).floor() as i32,
            ),
            radius: cell_radius(reach),
            ring: 0,
            step: 0,
            current: None,
            index: 0,
        }
    }

    /// The places of the meshes that are drawn from everywhere.
    pub fn wide_slots(&self) -> &[usize] {
        &self.wide
    }

    /// Puts a mesh into the grid, or into the list of the wide ones.
    ///
    /// The mesh is not in the grid at this point: `set` takes the old bounds
    /// out before it calls this, so there is never a duplicate to look for.
    fn remember(&mut self, candidate: CullCandidate) {
        let slot = self.index[&candidate.id];
        if candidate.is_wide() {
            self.wide.push(slot);
            return;
        }
        self.cells.entry(candidate.cell()).or_default().push(slot);
    }

    /// Takes a mesh out of the grid.
    fn forget(&mut self, slot: usize, candidate: CullCandidate) {
        if candidate.is_wide() {
            self.wide.retain(|place| *place != slot);
            return;
        }
        let cell = candidate.cell();
        let Some(meshes) = self.cells.get_mut(&cell) else {
            return;
        };
        if let Some(position) = meshes.iter().position(|place| *place == slot) {
            meshes.swap_remove(position);
        }
        if meshes.is_empty() {
            self.cells.remove(&cell);
        }
    }
}

/// The meshes of the cells around the camera.
pub struct NearbySlots<'a> {
    cells: &'a HashMap<(i32, i32), Vec<usize>>,
    center: (i32, i32),
    radius: i32,
    ring: i32,
    step: usize,
    current: Option<&'a [usize]>,
    index: usize,
}

impl Iterator for NearbySlots<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        loop {
            if let Some(meshes) = self.current {
                if self.index < meshes.len() {
                    let slot = meshes[self.index];
                    self.index += 1;
                    return Some(slot);
                }
                self.current = None;
            }
            if self.ring > self.radius {
                return None;
            }
            let count = if self.ring == 0 {
                1
            } else {
                8 * self.ring as usize
            };
            if self.step >= count {
                self.ring += 1;
                self.step = 0;
                continue;
            }
            let (offset_x, offset_z) = ring_offset(self.ring, self.step);
            self.step += 1;
            let cell = (self.center.0 + offset_x, self.center.1 + offset_z);
            if let Some(meshes) = self.cells.get(&cell) {
                self.current = Some(meshes.as_slice());
                self.index = 0;
            }
        }
    }
}

/// The cell of a ring around the middle, at a place in the ring.
///
/// The ring is the square of cells around the middle, and the places are
/// counted anticlockwise from the corner.
fn ring_offset(ring: i32, step: usize) -> (i32, i32) {
    if ring == 0 {
        return (0, 0);
    }
    let side = (2 * ring) as usize;
    let step = step % (4 * side);
    if step < side {
        (-ring + step as i32, -ring)
    } else if step < 2 * side {
        (ring, -ring + (step - side) as i32)
    } else if step < 3 * side {
        (ring - (step - 2 * side) as i32, ring)
    } else {
        (-ring, ring - (step - 3 * side) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(raw: u64, x: f32, z: f32, radius: f32) -> CullCandidate {
        CullCandidate {
            id: vela_core::EntityId(raw),
            center: Vec3::new(x, 0.0, z),
            radius,
            is_grass: false,
        }
    }

    fn ids(candidates: &[CullCandidate]) -> Vec<u64> {
        let mut ids: Vec<u64> = candidates.iter().map(|item| item.id.raw()).collect();
        ids.sort_unstable();
        ids
    }

    fn collect(
        cache: &mut CullCache,
        position: Vec3,
        reach: f32,
        selected: &[vela_core::EntityId],
    ) -> Vec<CullCandidate> {
        cache.set_selected(selected);
        let mut found: Vec<CullCandidate> = cache
            .nearby_slots(position, reach)
            .filter_map(|slot| cache.candidate(slot))
            .collect();
        for &slot in cache.wide_slots() {
            if let Some(candidate) = cache.candidate(slot) {
                found.push(candidate);
            }
        }
        found
    }

    #[test]
    fn the_cull_cache_replaces_the_bounds_of_one_entity() {
        // The forest has 113,700 meshes. The bounds of one of them are replaced
        // without walking the whole list.
        let mut cache = CullCache::new(7);
        let first = vela_core::EntityId(1);
        let second = vela_core::EntityId(2);
        let third = vela_core::EntityId(3);
        for id in [first, second, third] {
            cache.set(candidate(id.raw(), 0.0, 0.0, 1.0));
        }
        assert_eq!(cache.len(), 3);

        cache.set(candidate(second.raw(), 0.0, 5.0, 2.0));
        assert_eq!(cache.len(), 3);
        let moved = cache
            .candidate_of(second)
            .expect("the entity is in the cache");
        assert_eq!(moved.center, Vec3::new(0.0, 0.0, 5.0));
        assert_eq!(moved.radius, 2.0);
    }

    #[test]
    fn the_cull_cache_takes_an_entity_out_and_keeps_the_table_right() {
        // Taking an entity out leaves its place empty, and the table that says
        // where the bounds are has to agree with the list.
        let mut cache = CullCache::new(1);
        for raw in 1..=4 {
            cache.set(candidate(raw, 0.0, 0.0, 1.0));
        }
        cache.remove(vela_core::EntityId(2));
        assert_eq!(cache.len(), 3);
        assert!(!cache.index.contains_key(&vela_core::EntityId(2)));
        for (id, slot) in &cache.index {
            assert_eq!(
                cache.candidate(*slot).map(|item| item.id),
                Some(*id),
                "the table and the list disagree about {id}"
            );
        }
        // The bounds of the other entities are still right.
        for raw in [1, 3, 4] {
            let item = cache
                .candidate_of(vela_core::EntityId(raw))
                .expect("the entity is in the cache");
            assert_eq!(item.radius, 1.0);
        }
    }

    #[test]
    fn the_index_finds_the_same_meshes_as_the_whole_list() {
        // The index has to give the same answer as walking every bound. A mesh
        // that the index leaves out would disappear from the viewport.
        let mut cache = CullCache::new(1);
        let mut expected = Vec::new();
        for raw in 1..=400 {
            let x = (raw as f32) * 7.0 - 800.0;
            let z = ((raw * 13) % 97) as f32 * 11.0 - 500.0;
            cache.set(candidate(raw, x, z, 1.5));
            expected.push(candidate(raw, x, z, 1.5));
        }
        let position = Vec3::new(120.0, 0.0, -80.0);
        let reach = 200.0;
        let nearby = collect(&mut cache, position, reach, &[]);
        let found = ids(&nearby);
        // Every mesh that the walk over the whole list would have found has to
        // be in the index as well.
        for item in &expected {
            if (item.center - position).length() <= reach + item.radius {
                assert!(
                    found.contains(&item.id.raw()),
                    "the index lost the mesh {}",
                    item.id.raw()
                );
            }
        }
        // The index may hold a few more, because the cells are square and the
        // reach is a circle, but it must not hold the whole scene.
        assert!(nearby.len() < expected.len());
    }

    #[test]
    fn the_index_looks_at_far_fewer_meshes_than_the_whole_list() {
        // The point of the index. A forest of a kilometre has 113,703 meshes;
        // the camera has to look at a small part of it.
        let mut cache = CullCache::new(1);
        for raw in 0..20_000 {
            let x = (raw as f32) * 0.7 - 3000.0;
            let z = ((raw * 7) % 251) as f32 * 0.9 - 3000.0;
            cache.set(candidate(raw, x, z, 1.0));
        }
        let nearby = collect(&mut cache, Vec3::ZERO, 160.0, &[]);
        assert!(
            nearby.len() < cache.len() / 10,
            "the index looked at {} of {} meshes",
            nearby.len(),
            cache.len()
        );
    }

    #[test]
    fn a_moved_mesh_leaves_its_old_cell() {
        // A mesh that is moved must not be found twice, and must not be found
        // in the place it came from.
        let mut cache = CullCache::new(1);
        cache.set(candidate(1, 0.0, 0.0, 1.0));
        cache.set(candidate(1, 500.0, 500.0, 1.0));
        assert!(collect(&mut cache, Vec3::ZERO, 100.0, &[]).is_empty());
        assert_eq!(
            ids(&collect(
                &mut cache,
                Vec3::new(500.0, 0.0, 500.0),
                100.0,
                &[]
            )),
            vec![1]
        );
    }

    #[test]
    fn a_wide_mesh_is_drawn_from_everywhere() {
        // The ground of the forest is a kilometre wide. It is drawn whatever the
        // camera does, or the ground would disappear when the camera moves.
        let mut cache = CullCache::new(1);
        cache.set(candidate(1, 0.0, 0.0, 900.0));
        assert_eq!(
            ids(&collect(
                &mut cache,
                Vec3::new(4000.0, 0.0, 4000.0),
                100.0,
                &[]
            )),
            vec![1]
        );
    }

    #[test]
    fn a_selected_mesh_is_marked_and_the_mark_goes_away() {
        // The user has to be able to see what they picked, and the mark must
        // not stay when the selection changes.
        let mut cache = CullCache::new(1);
        cache.set(candidate(1, 0.0, 0.0, 1.0));
        cache.set(candidate(2, 0.0, 0.0, 1.0));
        cache.set_selected(&[vela_core::EntityId(2)]);
        let slot = cache.index[&vela_core::EntityId(2)];
        assert!(cache.is_selected(slot));
        assert!(!cache.is_selected(cache.index[&vela_core::EntityId(1)]));
        cache.set_selected(&[]);
        assert!(!cache.is_selected(slot));
    }

    #[test]
    fn the_cells_are_visited_from_the_middle_outwards() {
        // The cells around the camera are visited in rings, so that the meshes
        // that are closest to the camera come first.
        let mut cache = CullCache::new(1);
        for raw in 1..=9 {
            let angle = (raw as f32) * std::f32::consts::TAU / 9.0;
            cache.set(candidate(raw, angle.cos() * 40.0, angle.sin() * 40.0, 1.0));
        }
        let nearby = collect(&mut cache, Vec3::ZERO, 100.0, &[]);
        let first = nearby[0];
        let distance = first.center.length();
        for item in &nearby {
            assert!(
                item.center.length() >= distance - 1.0,
                "a mesh further away came first"
            );
        }
    }

    #[test]
    fn the_editor_reach_is_the_view_distance_capped_by_the_camera_far_plane() {
        // The old zoom-coupled reach was 160 m at the default zoom, so
        // objects ~250 m away (the village Presence heads from spawn)
        // were culled in the editor. The reach is now the project view
        // distance — independent of zoom by construction, since zoom is
        // not a parameter any more.
        assert_eq!(editor_reach(2000.0, 2000.0), 2000.0);
        // A scene camera whose far plane is closer still caps the reach:
        // past the far plane the GPU clips everything anyway.
        assert_eq!(editor_reach(1500.0, 2000.0), 1500.0);
        assert_eq!(editor_reach(500.0, 2000.0), 500.0);
        // A short authored view distance wins over a far plane.
        assert_eq!(editor_reach(1500.0, 600.0), 600.0);
        // A broken value on one side falls back to the other instead of
        // rendering the scene empty.
        assert_eq!(editor_reach(f32::NAN, 2000.0), 2000.0);
        assert_eq!(editor_reach(1500.0, f32::NAN), 1500.0);
        assert_eq!(editor_reach(0.0, 0.0), 0.0);
    }

    #[test]
    fn the_search_reaches_far_enough() {
        // The camera can be anywhere inside its cell, so the search has to be
        // one cell wider than the reach, and the bounds of the widest mesh in
        // the grid have to be inside it as well.
        for reach in [64.0, 160.0, 420.0, 2000.0] {
            let radius = cell_radius(reach);
            // What the search reaches from the camera in the worst direction:
            // the camera can be a whole cell away from the edge of its own
            // cell.
            let guaranteed = radius as f32 * CELL_SIZE - CELL_SIZE;
            assert!(
                guaranteed >= reach + WIDE_RADIUS,
                "the search of {reach} m does not reach far enough"
            );
            assert!(
                guaranteed < reach + WIDE_RADIUS + CELL_SIZE,
                "the search of {reach} m is larger than it has to be"
            );
        }
    }

    #[test]
    fn a_mesh_whose_bounds_overlap_the_reach_is_not_lost() {
        // A mesh whose middle is outside the reach but whose bounds reach into
        // it is still on screen. The index has to find it.
        let mut cache = CullCache::new(1);
        let reach = 160.0;
        // The camera sits in the middle of its cell, and the mesh is on the far
        // side, with a wide bound that reaches back to the reach circle.
        cache.set(candidate(1, 0.0, 0.0, WIDE_RADIUS));
        let edge = reach + WIDE_RADIUS - 1.0;
        cache.set(candidate(2, edge, 0.0, WIDE_RADIUS));
        let found = ids(&collect(&mut cache, Vec3::new(16.0, 0.0, 16.0), reach, &[]));
        assert!(found.contains(&2), "the index lost the mesh at the edge");
    }

    #[test]
    fn every_cell_of_a_ring_is_visited_once() {
        for ring in 1..4 {
            let mut seen = Vec::new();
            for step in 0..(8 * ring as usize) {
                seen.push(ring_offset(ring, step));
            }
            let mut sorted = seen.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), seen.len(), "the ring {ring} has a copy");
        }
    }
}
