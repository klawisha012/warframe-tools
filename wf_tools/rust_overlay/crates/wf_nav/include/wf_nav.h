#ifndef WF_NAV_H
#define WF_NAV_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Status codes returned by wf_nav C-ABI functions. */
enum WfNavStatus {
    WF_NAV_OK                =  0,
    WF_NAV_ERR_NULL          = -1,
    WF_NAV_ERR_INVALID_STATE = -2,
    WF_NAV_ERR_NO_PATH       = -3,
    WF_NAV_ERR_PANIC         = -4
};

/* MPC action IDs returned via wf_nav_mpc_step(). */
enum WfNavActionId {
    WF_NAV_ACTION_SPRINT      = 0,
    WF_NAV_ACTION_SLIDE       = 1,
    WF_NAV_ACTION_GROUND_ROLL = 2,
    WF_NAV_ACTION_BULLET_JUMP = 3,
    WF_NAV_ACTION_AIR_ROLL    = 4,
    WF_NAV_ACTION_AIM_GLIDE   = 5,
    WF_NAV_ACTION_DOUBLE_JUMP = 6,
    WF_NAV_ACTION_WALL_HOP    = 7,
    WF_NAV_ACTION_AIR_COAST   = 8
};

/* Opaque navigation world handle. */
typedef struct WfNavWorld WfNavWorld;

/* Allocate a new empty navigation world. Returns NULL on failure. */
WfNavWorld* wf_nav_world_create(void);

/* Destroy a world previously created by wf_nav_world_create(). Safe on NULL. */
void wf_nav_world_destroy(WfNavWorld* world);

/*
 * Load a navmesh from tightly packed buffers:
 *   verts_ptr: vert_count * 3 floats ([x, y, z] per vertex)
 *   edges_ptr: edge_count * 4 uint16s ([v0, v1, poly_a, poly_b] per edge,
 *              poly_b == 0xFFFF for boundary edges)
 * Rebuilds the navigation graph using any previously loaded PhysX geometry.
 */
int32_t wf_nav_load_navmesh(
    WfNavWorld* world,
    const float* verts_ptr,
    size_t vert_count,
    const uint16_t* edges_ptr,
    size_t edge_count
);

/*
 * Load static PhysX collision triangles:
 *   tris_ptr: tri_count * 9 floats ([ax,ay,az, bx,by,bz, cx,cy,cz] per triangle)
 * Passing tri_count == 0 clears the loaded PhysX geometry.
 * Rebuilds the navigation graph if a navmesh is already loaded.
 */
int32_t wf_nav_load_physx_tris(
    WfNavWorld* world,
    const float* tris_ptr,
    size_t tri_count
);

/*
 * Query an optimized 3D path from start[3] to goal[3].
 * On WF_NAV_OK:
 *   *out_pts   receives an owned buffer of (*out_len * 3) floats ([x, y, z] per point)
 *   *out_jumps receives an owned buffer of (*out_len) bytes (1 if segment i->i+1 is a jump)
 *   *out_len   receives the number of waypoints
 * Caller must release *out_pts and *out_jumps via wf_nav_free_path().
 */
int32_t wf_nav_query_path(
    const WfNavWorld* world,
    const float* start,
    const float* goal,
    float** out_pts,
    uint8_t** out_jumps,
    size_t* out_len
);

/* Free buffers allocated by wf_nav_query_path(). Safe on NULL or len == 0. */
void wf_nav_free_path(float* pts, uint8_t* jumps, size_t len);

/*
 * Sample normalized XZ guidance direction (out_dir_xz[2]) and cost-to-go (*out_cost)
 * from pos[3] toward goal[3].
 */
int32_t wf_nav_flow_sample(
    const WfNavWorld* world,
    const float* pos,
    const float* goal,
    float* out_dir_xz,
    float* out_cost
);

/*
 * Run one receding-horizon MPC step from pos[3], vel[3], yaw (radians) toward goal[3].
 * Writes WfNavActionId to *out_action_id, bullet-jump pitch (or 0) to *out_pitch_rad,
 * and trajectory score to *out_score.
 */
int32_t wf_nav_mpc_step(
    const WfNavWorld* world,
    const float* pos,
    const float* vel,
    float yaw,
    const float* goal,
    int32_t* out_action_id,
    float* out_pitch_rad,
    float* out_score
);

#ifdef __cplusplus
}
#endif

#endif /* WF_NAV_H */
