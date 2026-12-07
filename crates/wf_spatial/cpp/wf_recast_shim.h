#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Area IDs matching crates/wf_spatial/src/navmesh/types.rs
#define WF_AREA_WALKABLE 1
#define WF_AREA_PIT      2
#define WF_AREA_PARKOUR  3
#define WF_AREA_HAZARD   4
#define WF_AREA_LOW_CEIL 5
#define WF_AREA_WIDE     6
#define WF_AREA_NARROW   7

typedef struct WfNavMesh WfNavMesh;
typedef struct WfNavMeshQuery WfNavMeshQuery;
typedef struct WfTilePolyMesh WfTilePolyMesh;

typedef struct WfBakeConfig {
    float tile_size_m;
    float cell_size_m;
    float cell_height_m;
    float agent_radius_m;
    float agent_height_m;
    float agent_max_climb_m;
    float agent_max_slope_deg;
} WfBakeConfig;

typedef struct WfOffMeshLink {
    float start[3];
    float end[3];
    float radius;
    uint32_t user_id;
    uint8_t bidirectional;
    uint8_t area;
} WfOffMeshLink;

typedef struct WfBorderEdge {
    float a[3];
    float b[3];
    float outward_xz[2];
    uint64_t poly_ref;
} WfBorderEdge;

typedef struct WfNavPoly {
    float verts[6][3];
    uint8_t vert_count;
    uint8_t area;
    uint64_t poly_ref;
} WfNavPoly;

typedef struct WfStraightPathStep {
    float pos[3];
    uint8_t is_offmesh_link;
    uint32_t link_user_id;
} WfStraightPathStep;

typedef struct WfDynamicCostBox {
    float lo[3];
    float hi[3];
    float cost_mult;
} WfDynamicCostBox;

typedef struct WfCorridorPortal {
    float left[3];
    float right[3];
    uint8_t area;
    uint8_t is_offmesh_link;
    uint32_t link_user_id;
    uint64_t poly_ref;
} WfCorridorPortal;

typedef struct WfSolidBox {
    float center[3];
    float axis_x[3];
    float axis_y[3];
    float axis_z[3];
    float half[3];
    float aabb_lo[3];
    float aabb_hi[3];
} WfSolidBox;

#define WF_SOLID_CONVEX_MAX_PLANES 24

typedef struct WfSolidConvex {
    float planes[WF_SOLID_CONVEX_MAX_PLANES][4];
    int32_t plane_count;
    float aabb_lo[3];
    float aabb_hi[3];
} WfSolidConvex;

typedef float (*WfLinkCostCallback)(void* user_data, uint32_t user_id, float dist);

// Bake a single Recast/Detour tile.
// On success returns 1 and writes dtAlloc'd buffer to *out_data / *out_size; caller must free via wf_free_tile_data.
int wf_bake_tile(
    int32_t tx,
    int32_t tz,
    const float bounds_lo[3],
    const float bounds_hi[3],
    const float* verts,
    int32_t vert_count,
    const int32_t* tris,
    int32_t tri_count,
    const WfBakeConfig* cfg,
    const WfOffMeshLink* links,
    int32_t link_count,
    uint8_t** out_data,
    int32_t* out_size
);

void wf_free_tile_data(uint8_t* data);

// Pass-1 Recast voxelization + polymesh build; keeps rcPolyMesh/rcPolyMeshDetail alive so Pass 2
// can attach off-mesh links via wf_polymesh_build_tile_data without re-running Recast.
// Also writes the initial 0-link Detour tile into *out_base_data / *out_base_size.
WfTilePolyMesh* wf_bake_tile_polymesh(
    int32_t tx,
    int32_t tz,
    const float bounds_lo[3],
    const float bounds_hi[3],
    const float* verts,
    int32_t vert_count,
    const int32_t* tris,
    int32_t tri_count,
    const WfBakeConfig* cfg,
    const WfSolidBox* solid_boxes,
    int32_t solid_box_count,
    const WfSolidConvex* solid_convexes,
    int32_t solid_convex_count,
    uint8_t** out_base_data,
    int32_t* out_base_size
);

// Serializes a Detour tile from a pre-baked WfTilePolyMesh + optional off-mesh links.
int wf_polymesh_build_tile_data(
    const WfTilePolyMesh* pm,
    const WfOffMeshLink* links,
    int32_t link_count,
    uint8_t** out_data,
    int32_t* out_size
);

void wf_free_tile_polymesh(WfTilePolyMesh* pm);

WfNavMesh* wf_navmesh_create(
    const float origin[3],
    float tile_size_m,
    int32_t max_tiles,
    int32_t max_polys
);

void wf_navmesh_destroy(WfNavMesh* nav);

WfNavMeshQuery* wf_query_create(const WfNavMesh* nav, int32_t max_nodes);
void wf_query_destroy(WfNavMeshQuery* query);

// Adds (or replaces) a tile from raw serialized bytes. Returns 1 on success, 0 on failure.
int wf_navmesh_add_tile(WfNavMesh* nav, const uint8_t* data, int32_t data_size);

// Removes a tile at (tx, tz, layer 0). Returns 1 if removed, 0 otherwise.
int wf_navmesh_remove_tile(WfNavMesh* nav, int32_t tx, int32_t tz);

// Returns 1 if a tile is mounted covering world position `pos`, 0 otherwise.
int wf_navmesh_has_tile_at(const WfNavMesh* nav, const float pos[3]);

// Marks all polygons intersecting [lo, hi] with `area` in O(1) without tile rebuild.
void wf_navmesh_mark_box_area(
    WfNavMesh* nav,
    WfNavMeshQuery* query,
    const float lo[3],
    const float hi[3],
    uint8_t area
);

// Exports non-portal border edges of tile (tx, tz).
// If out_edges is null or cap == 0, returns total border edge count without writing.
int32_t wf_navmesh_export_tile_borders(
    const WfNavMesh* nav,
    int32_t tx,
    int32_t tz,
    WfBorderEdge* out_edges,
    int32_t cap
);

int32_t wf_navmesh_export_tile_polys(
    const WfNavMesh* nav,
    int32_t tx,
    int32_t tz,
    WfNavPoly* out_polys,
    int32_t cap
);

// Runs findNearestPoly + findPath + findStraightPath with custom dtQueryFilter::getCost.
// Returns number of steps written (>0) on success, 0 on failure.
// Writes *out_reached_goal = 1 if complete path reached goal poly, 0 if partial.
int32_t wf_navmesh_find_straight_path(
    const WfNavMesh* nav,
    WfNavMeshQuery* query,
    const float start[3],
    const float goal[3],
    WfLinkCostCallback cost_cb,
    void* cost_user_data,
    WfStraightPathStep* out_steps,
    int32_t max_steps,
    uint8_t* out_reached_goal
);

// Runs findNearestPoly + findPath + portal extraction with read-only dynamic obstacle cost boxes.
// Returns number of portals written (>= 0) on success, or -1 on failure.
int32_t wf_navmesh_find_portal_corridor(
    const WfNavMesh* nav,
    WfNavMeshQuery* query,
    const float start[3],
    const float goal[3],
    WfLinkCostCallback cost_cb,
    void* cost_user_data,
    const WfDynamicCostBox* dyn_boxes,
    int32_t dyn_box_count,
    float out_start_pos[3],
    float out_end_pos[3],
    WfCorridorPortal* out_portals,
    int32_t max_portals,
    int32_t* out_poly_count,
    uint8_t* out_reached_goal
);

// Projects a movement step `start -> target` along walkable NavMesh surface (`dtNavMeshQuery::moveAlongSurface`).
// Returns 1 and writes clamped position to `out_pos` on success, 0 if no tile/polygon covers `start`.
int wf_navmesh_move_along_surface(
    const WfNavMesh* nav,
    WfNavMeshQuery* query,
    const float start[3],
    const float target[3],
    float out_pos[3]
);

#ifdef __cplusplus
}
#endif
