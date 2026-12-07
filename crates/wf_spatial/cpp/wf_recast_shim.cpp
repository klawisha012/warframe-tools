#include "wf_recast_shim.h"

#include "Recast.h"
#include "DetourAlloc.h"
#include "DetourCommon.h"
#include "DetourNavMesh.h"
#include "DetourNavMeshBuilder.h"
#include "DetourNavMeshQuery.h"

#include <cmath>
#include <cstring>
#include <vector>

namespace {

constexpr unsigned short WF_POLYFLAGS_WALK = 0x01;
constexpr unsigned short WF_POLYFLAGS_PARKOUR = 0x02;
constexpr unsigned short WF_POLYFLAGS_ALL = 0xFFFF;

static inline bool seg_hits_aabb_3d(
    const float a[3],
    const float b[3],
    const float lo[3],
    const float hi[3]
) {
    float tmin = 0.0f;
    float tmax = 1.0f;
    for (int k = 0; k < 3; ++k) {
        const float d = b[k] - a[k];
        if (std::fabs(d) < 1e-7f) {
            if (a[k] < lo[k] || a[k] > hi[k]) return false;
        } else {
            const float inv = 1.0f / d;
            float t0 = (lo[k] - a[k]) * inv;
            float t1 = (hi[k] - a[k]) * inv;
            if (t0 > t1) {
                const float tmp = t0;
                t0 = t1;
                t1 = tmp;
            }
            if (t0 > tmin) tmin = t0;
            if (t1 < tmax) tmax = t1;
            if (tmin > tmax) return false;
        }
    }
    return true;
}

class WfQueryFilter final : public dtQueryFilter {
public:
    WfQueryFilter(
        WfLinkCostCallback cb,
        void* user_data,
        const WfDynamicCostBox* dyn_boxes = nullptr,
        int32_t dyn_box_count = 0
    )
        : m_cb(cb),
          m_user_data(user_data),
          m_dyn_boxes(dyn_boxes),
          m_dyn_box_count(dyn_box_count) {
        setIncludeFlags(WF_POLYFLAGS_ALL);
        setExcludeFlags(0);
        // Time-weighted admissible costs (all >= 1.0 so Detour Euclidean A* heuristic stays admissible).
        setAreaCost(WF_AREA_WIDE, 1.0f);
        setAreaCost(WF_AREA_WALKABLE, 1.35f);
        setAreaCost(WF_AREA_NARROW, 2.0f);
        setAreaCost(WF_AREA_HAZARD, 25.0f);
        setAreaCost(WF_AREA_LOW_CEIL, 12.0f);
    }

    bool passFilter(
        const dtPolyRef ref,
        const dtMeshTile* tile,
        const dtPoly* poly
    ) const override {
        if (!poly) return false;
        if (poly->getArea() == WF_AREA_PIT) return false;
        return dtQueryFilter::passFilter(ref, tile, poly);
    }

    float getCost(
        const float* pa,
        const float* pb,
        const dtPolyRef prevRef,
        const dtMeshTile* prevTile,
        const dtPoly* prevPoly,
        const dtPolyRef curRef,
        const dtMeshTile* curTile,
        const dtPoly* curPoly,
        const dtPolyRef nextRef,
        const dtMeshTile* nextTile,
        const dtPoly* nextPoly
    ) const override {
        if (m_cb && curPoly && curPoly->getType() == DT_POLYTYPE_OFFMESH_CONNECTION &&
            curTile && curTile->header && curTile->offMeshCons) {
            const int polyIdx = static_cast<int>(curPoly - curTile->polys);
            const int conIdx = polyIdx - curTile->header->offMeshBase;
            if (conIdx >= 0 && conIdx < curTile->header->offMeshConCount) {
                const uint32_t userId = curTile->offMeshCons[conIdx].userId;
                const float dist = dtVdist(pa, pb);
                const float c = m_cb(m_user_data, userId, dist);
                if (!std::isfinite(c) || c >= 1e9f) {
                    return 1e6f;
                }
                return c < 0.0f ? 0.0f : c;
            }
        }
        float baseCost = dtQueryFilter::getCost(
            pa, pb,
            prevRef, prevTile, prevPoly,
            curRef, curTile, curPoly,
            nextRef, nextTile, nextPoly
        );
        if (m_dyn_boxes && m_dyn_box_count > 0 && pa && pb) {
            const float a_torso[3] = { pa[0], pa[1] + 0.85f, pa[2] };
            const float b_torso[3] = { pb[0], pb[1] + 0.85f, pb[2] };
            float max_mult = 1.0f;
            float flat_penalty = 0.0f;
            for (int32_t i = 0; i < m_dyn_box_count; ++i) {
                const WfDynamicCostBox& box = m_dyn_boxes[i];
                if (seg_hits_aabb_3d(a_torso, b_torso, box.lo, box.hi)) {
                    if (box.cost_mult <= 0.0f) {
                        flat_penalty += 5000.0f;
                    } else {
                        if (box.cost_mult > max_mult) max_mult = box.cost_mult;
                        if (box.cost_mult >= 40.0f) flat_penalty += 15.0f;
                    }
                }
            }
            if (max_mult > 1.0f || flat_penalty > 0.0f) {
                baseCost = baseCost * max_mult + flat_penalty;
            }
        }
        return baseCost;
    }

private:
    WfLinkCostCallback m_cb;
    void* m_user_data;
    const WfDynamicCostBox* m_dyn_boxes;
    int32_t m_dyn_box_count;
};

struct RcGuard {
    rcHeightfield* solid = nullptr;
    rcCompactHeightfield* chf = nullptr;
    rcContourSet* cset = nullptr;
    rcPolyMesh* pmesh = nullptr;
    rcPolyMeshDetail* dmesh = nullptr;

    ~RcGuard() {
        if (dmesh) rcFreePolyMeshDetail(dmesh);
        if (pmesh) rcFreePolyMesh(pmesh);
        if (cset) rcFreeContourSet(cset);
        if (chf) rcFreeCompactHeightfield(chf);
        if (solid) rcFreeHeightField(solid);
    }
};

// 2-pass chamfer (2-3) geodesic dilation on `rcCompactHeightfield` matching `calculateDistanceField`.
// Marks every walkable span reachable within `dilate_dist` chamfer units of a span whose
// `chf.dist >= seed_dist` (morphological opening: exact local corridor-width classification
// without concentric rings or room-border fragmentation).
void compute_clearance_opening_mask(
    const rcCompactHeightfield& chf,
    uint16_t seed_dist,
    uint16_t dilate_dist,
    std::vector<uint8_t>& out_mask
) {
    const int n = chf.spanCount;
    const int w = chf.width;
    const int h = chf.height;
    std::vector<uint16_t> d(static_cast<size_t>(n), 0xffff);
    for (int i = 0; i < n; ++i) {
        if (chf.areas[i] != RC_NULL_AREA && chf.dist[i] >= seed_dist) {
            d[i] = 0;
        }
    }

    // Forward pass (-x, -z, and diagonals).
    for (int z = 0; z < h; ++z) {
        for (int x = 0; x < w; ++x) {
            const rcCompactCell& c = chf.cells[x + z * w];
            for (int i = static_cast<int>(c.index), ni = static_cast<int>(c.index + c.count); i < ni; ++i) {
                if (chf.areas[i] == RC_NULL_AREA) continue;
                const rcCompactSpan& s = chf.spans[i];
                if (rcGetCon(s, 0) != RC_NOT_CONNECTED) {
                    const int ax = x + rcGetDirOffsetX(0);
                    const int az = z + rcGetDirOffsetY(0);
                    const int ai = static_cast<int>(chf.cells[ax + az * w].index) + rcGetCon(s, 0);
                    if (chf.areas[ai] != RC_NULL_AREA) {
                        if (d[ai] < 0xfffd && d[ai] + 2 < d[i]) d[i] = static_cast<uint16_t>(d[ai] + 2);
                        const rcCompactSpan& as = chf.spans[ai];
                        if (rcGetCon(as, 3) != RC_NOT_CONNECTED) {
                            const int aax = ax + rcGetDirOffsetX(3);
                            const int aaz = az + rcGetDirOffsetY(3);
                            const int aai = static_cast<int>(chf.cells[aax + aaz * w].index) + rcGetCon(as, 3);
                            if (chf.areas[aai] != RC_NULL_AREA && d[aai] < 0xfffc && d[aai] + 3 < d[i]) {
                                d[i] = static_cast<uint16_t>(d[aai] + 3);
                            }
                        }
                    }
                }
                if (rcGetCon(s, 3) != RC_NOT_CONNECTED) {
                    const int ax = x + rcGetDirOffsetX(3);
                    const int az = z + rcGetDirOffsetY(3);
                    const int ai = static_cast<int>(chf.cells[ax + az * w].index) + rcGetCon(s, 3);
                    if (chf.areas[ai] != RC_NULL_AREA) {
                        if (d[ai] < 0xfffd && d[ai] + 2 < d[i]) d[i] = static_cast<uint16_t>(d[ai] + 2);
                        const rcCompactSpan& as = chf.spans[ai];
                        if (rcGetCon(as, 2) != RC_NOT_CONNECTED) {
                            const int aax = ax + rcGetDirOffsetX(2);
                            const int aaz = az + rcGetDirOffsetY(2);
                            const int aai = static_cast<int>(chf.cells[aax + aaz * w].index) + rcGetCon(as, 2);
                            if (chf.areas[aai] != RC_NULL_AREA && d[aai] < 0xfffc && d[aai] + 3 < d[i]) {
                                d[i] = static_cast<uint16_t>(d[aai] + 3);
                            }
                        }
                    }
                }
            }
        }
    }

    // Backward pass (+x, +z, and diagonals).
    for (int z = h - 1; z >= 0; --z) {
        for (int x = w - 1; x >= 0; --x) {
            const rcCompactCell& c = chf.cells[x + z * w];
            for (int i = static_cast<int>(c.index), ni = static_cast<int>(c.index + c.count); i < ni; ++i) {
                if (chf.areas[i] == RC_NULL_AREA) continue;
                const rcCompactSpan& s = chf.spans[i];
                if (rcGetCon(s, 2) != RC_NOT_CONNECTED) {
                    const int ax = x + rcGetDirOffsetX(2);
                    const int az = z + rcGetDirOffsetY(2);
                    const int ai = static_cast<int>(chf.cells[ax + az * w].index) + rcGetCon(s, 2);
                    if (chf.areas[ai] != RC_NULL_AREA) {
                        if (d[ai] < 0xfffd && d[ai] + 2 < d[i]) d[i] = static_cast<uint16_t>(d[ai] + 2);
                        const rcCompactSpan& as = chf.spans[ai];
                        if (rcGetCon(as, 1) != RC_NOT_CONNECTED) {
                            const int aax = ax + rcGetDirOffsetX(1);
                            const int aaz = az + rcGetDirOffsetY(1);
                            const int aai = static_cast<int>(chf.cells[aax + aaz * w].index) + rcGetCon(as, 1);
                            if (chf.areas[aai] != RC_NULL_AREA && d[aai] < 0xfffc && d[aai] + 3 < d[i]) {
                                d[i] = static_cast<uint16_t>(d[aai] + 3);
                            }
                        }
                    }
                }
                if (rcGetCon(s, 1) != RC_NOT_CONNECTED) {
                    const int ax = x + rcGetDirOffsetX(1);
                    const int az = z + rcGetDirOffsetY(1);
                    const int ai = static_cast<int>(chf.cells[ax + az * w].index) + rcGetCon(s, 1);
                    if (chf.areas[ai] != RC_NULL_AREA) {
                        if (d[ai] < 0xfffd && d[ai] + 2 < d[i]) d[i] = static_cast<uint16_t>(d[ai] + 2);
                        const rcCompactSpan& as = chf.spans[ai];
                        if (rcGetCon(as, 0) != RC_NOT_CONNECTED) {
                            const int aax = ax + rcGetDirOffsetX(0);
                            const int aaz = az + rcGetDirOffsetY(0);
                            const int aai = static_cast<int>(chf.cells[aax + aaz * w].index) + rcGetCon(as, 0);
                            if (chf.areas[aai] != RC_NULL_AREA && d[aai] < 0xfffc && d[aai] + 3 < d[i]) {
                                d[i] = static_cast<uint16_t>(d[aai] + 3);
                            }
                        }
                    }
                }
            }
        }
    }

    out_mask.assign(static_cast<size_t>(n), 0);
    for (int i = 0; i < n; ++i) {
        if (d[i] <= dilate_dist) {
            out_mask[i] = 1;
        }
    }
}

} // namespace

struct WfNavMesh {
    dtNavMesh* mesh = nullptr;
};

struct WfNavMeshQuery {
    dtNavMeshQuery* query = nullptr;
};

struct WfTilePolyMesh {
    int32_t tx = 0;
    int32_t tz = 0;
    float cs = 0.0f;
    float ch = 0.0f;
    float agent_height_m = 0.0f;
    float agent_radius_m = 0.0f;
    float agent_max_climb_m = 0.0f;
    rcPolyMesh* pmesh = nullptr;
    rcPolyMeshDetail* dmesh = nullptr;

    ~WfTilePolyMesh() {
        if (dmesh) rcFreePolyMeshDetail(dmesh);
        if (pmesh) rcFreePolyMesh(pmesh);
    }
};

namespace {

int build_tile_data_internal(
    const WfTilePolyMesh& pm,
    const WfOffMeshLink* links,
    int32_t link_count,
    uint8_t** out_data,
    int32_t* out_size
) {
    if (!pm.pmesh || !pm.dmesh || !out_data || !out_size) {
        return 0;
    }
    *out_data = nullptr;
    *out_size = 0;

    dtNavMeshCreateParams params;
    std::memset(&params, 0, sizeof(params));
    params.verts = pm.pmesh->verts;
    params.vertCount = pm.pmesh->nverts;
    params.polys = pm.pmesh->polys;
    params.polyAreas = pm.pmesh->areas;
    params.polyFlags = pm.pmesh->flags;
    params.polyCount = pm.pmesh->npolys;
    params.nvp = pm.pmesh->nvp;
    params.detailMeshes = pm.dmesh->meshes;
    params.detailVerts = pm.dmesh->verts;
    params.detailVertsCount = pm.dmesh->nverts;
    params.detailTris = pm.dmesh->tris;
    params.detailTriCount = pm.dmesh->ntris;
    params.walkableHeight = pm.agent_height_m;
    params.walkableRadius = pm.agent_radius_m;
    params.walkableClimb = pm.agent_max_climb_m;
    params.tileX = pm.tx;
    params.tileY = pm.tz;
    params.tileLayer = 0;
    rcVcopy(params.bmin, pm.pmesh->bmin);
    rcVcopy(params.bmax, pm.pmesh->bmax);
    params.cs = pm.cs;
    params.ch = pm.ch;
    params.buildBvTree = true;

    std::vector<float> omVerts;
    std::vector<float> omRad;
    std::vector<unsigned char> omDir;
    std::vector<unsigned char> omAreas;
    std::vector<unsigned short> omFlags;
    std::vector<unsigned int> omUserId;

    if (links && link_count > 0) {
        omVerts.reserve(static_cast<size_t>(link_count) * 6);
        omRad.reserve(static_cast<size_t>(link_count));
        omDir.reserve(static_cast<size_t>(link_count));
        omAreas.reserve(static_cast<size_t>(link_count));
        omFlags.reserve(static_cast<size_t>(link_count));
        omUserId.reserve(static_cast<size_t>(link_count));

        for (int32_t i = 0; i < link_count; ++i) {
            const WfOffMeshLink& l = links[i];
            omVerts.push_back(l.start[0]);
            omVerts.push_back(l.start[1]);
            omVerts.push_back(l.start[2]);
            omVerts.push_back(l.end[0]);
            omVerts.push_back(l.end[1]);
            omVerts.push_back(l.end[2]);
            omRad.push_back(l.radius > 0.0f ? l.radius : std::fmax(pm.agent_radius_m * 1.5f, 0.5f));
            omDir.push_back(l.bidirectional ? DT_OFFMESH_CON_BIDIR : 0);
            omAreas.push_back(l.area ? l.area : WF_AREA_PARKOUR);
            omFlags.push_back(WF_POLYFLAGS_PARKOUR);
            omUserId.push_back(l.user_id);
        }

        params.offMeshConVerts = omVerts.data();
        params.offMeshConRad = omRad.data();
        params.offMeshConDir = omDir.data();
        params.offMeshConAreas = omAreas.data();
        params.offMeshConFlags = omFlags.data();
        params.offMeshConUserID = omUserId.data();
        params.offMeshConCount = link_count;
    }

    unsigned char* navData = nullptr;
    int navDataSize = 0;
    if (!dtCreateNavMeshData(&params, &navData, &navDataSize)) {
        return 0;
    }

    *out_data = navData;
    *out_size = navDataSize;
    return 1;
}

WfTilePolyMesh* bake_tile_polymesh_internal(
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
    int32_t solid_convex_count
) {
    if (!bounds_lo || !bounds_hi || !verts || !tris || !cfg) {
        return nullptr;
    }
    if (vert_count <= 0 || tri_count <= 0 || cfg->cell_size_m <= 0.0f || cfg->cell_height_m <= 0.0f) {
        return nullptr;
    }

    rcContext ctx(false);
    rcConfig rcfg;
    std::memset(&rcfg, 0, sizeof(rcfg));

    rcfg.cs = cfg->cell_size_m;
    rcfg.ch = cfg->cell_height_m;
    rcfg.walkableSlopeAngle = cfg->agent_max_slope_deg;
    rcfg.walkableHeight = std::max(1, static_cast<int>(std::floor(cfg->agent_height_m / rcfg.ch)));
    rcfg.walkableClimb = static_cast<int>(std::floor(cfg->agent_max_climb_m / rcfg.ch));
    rcfg.walkableRadius = cfg->agent_radius_m > 0.0f
        ? std::max(1, static_cast<int>(std::floor(cfg->agent_radius_m / rcfg.cs)))
        : 0;
    rcfg.maxEdgeLen = static_cast<int>(8.0f / rcfg.cs);
    rcfg.maxSimplificationError = 1.6f;
    // Drop < 0.80 m^2 pipe caps / crate tops / railing slivers while preserving >= 1 m ledges.
    rcfg.minRegionArea = std::max(4, static_cast<int>(std::round(0.80f / (rcfg.cs * rcfg.cs))));
    rcfg.mergeRegionArea = 100;
    rcfg.maxVertsPerPoly = 6;
    rcfg.tileSize = static_cast<int>(std::round(cfg->tile_size_m / rcfg.cs));
    rcfg.borderSize = rcfg.walkableRadius + 2;
    rcfg.width = rcfg.tileSize + rcfg.borderSize * 2;
    rcfg.height = rcfg.tileSize + rcfg.borderSize * 2;
    // Sample detail heightfield at >= 3.0 m intervals (exact on flat rooms/ramps, 3-4x faster Pass 1).
    rcfg.detailSampleDist = std::fmax(rcfg.cs * 12.0f, 3.0f);
    rcfg.detailSampleMaxError = rcfg.ch * 2.0f;

    rcVcopy(rcfg.bmin, bounds_lo);
    rcVcopy(rcfg.bmax, bounds_hi);
    rcfg.bmin[0] -= rcfg.borderSize * rcfg.cs;
    rcfg.bmin[2] -= rcfg.borderSize * rcfg.cs;
    rcfg.bmax[0] += rcfg.borderSize * rcfg.cs;
    rcfg.bmax[2] += rcfg.borderSize * rcfg.cs;

    RcGuard g;
    g.solid = rcAllocHeightfield();
    if (!g.solid) return nullptr;
    if (!rcCreateHeightfield(&ctx, *g.solid, rcfg.width, rcfg.height, rcfg.bmin, rcfg.bmax, rcfg.cs, rcfg.ch)) {
        return nullptr;
    }

    std::vector<unsigned char> triAreas(static_cast<size_t>(tri_count), 0);
    rcMarkWalkableTriangles(
        &ctx,
        rcfg.walkableSlopeAngle,
        verts,
        vert_count,
        tris,
        tri_count,
        triAreas.data()
    );

    if (!rcRasterizeTriangles(
        &ctx,
        verts,
        vert_count,
        tris,
        triAreas.data(),
        tri_count,
        *g.solid,
        rcfg.walkableClimb
    )) {
        return nullptr;
    }

    rcFilterLowHangingWalkableObstacles(&ctx, rcfg.walkableClimb, *g.solid);

    // Bridge narrow static floor seams (<= 0.85 m, e.g. 0.25..0.75 m Void tile-connector door sills)
    // where walkable floor exists on both opposite sides at matching height and open headroom
    // >= walkableHeight (or >= 1.75 m for wider 0.50..0.85 m seams) exists above (never bridges
    // walls, railings, barriers, or cliffs).
    {
        const int w = g.solid->width;
        const int h = g.solid->height;
        const int max_gap = std::min(7, std::max(2, static_cast<int>(std::ceil(0.875f / rcfg.cs))));
        const int climb = rcfg.walkableClimb;
        const int req_h = rcfg.walkableHeight;
        const int standing_req_h = std::max(req_h, static_cast<int>(std::ceil(1.75f / rcfg.ch)));
        struct SeamSpan {
            int x;
            int z;
            uint16_t smin;
            uint16_t smax;
        };
        std::vector<SeamSpan> fills;
        auto col_headroom_clear = [&](int cx, int cz, int y_lo, int y_hi, int need_h) -> bool {
            const int ceil_req = y_hi + need_h;
            for (const rcSpan* sp = g.solid->spans[cx + cz * w]; sp; sp = sp->next) {
                const int smin = static_cast<int>(sp->smin);
                const int smax = static_cast<int>(sp->smax);
                if (smax > y_lo + 1 && smin < ceil_req) {
                    return false;
                }
            }
            return true;
        };
        auto col_has_walkable_near = [&](int cx, int cz, int y_ref) -> bool {
            for (const rcSpan* sp = g.solid->spans[cx + cz * w]; sp; sp = sp->next) {
                if (sp->area == RC_NULL_AREA) continue;
                const int smax = static_cast<int>(sp->smax);
                if (std::abs(smax - y_ref) <= climb) {
                    const int next_min = sp->next ? static_cast<int>(sp->next->smin) : RC_SPAN_MAX_HEIGHT;
                    if (next_min - smax >= req_h) return true;
                }
            }
            return false;
        };
        const int dirs[2][2] = { {1, 0}, {0, 1} };
        for (int z = 1; z < h - 1; ++z) {
            for (int x = 1; x < w - 1; ++x) {
                int filled_ys[8];
                int filled_cnt = 0;
                for (int axis = 0; axis < 2; ++axis) {
                    const int dx = dirs[axis][0];
                    const int dz = dirs[axis][1];
                    for (int dL = 1; dL <= max_gap; ++dL) {
                        const int lx = x - dL * dx;
                        const int lz = z - dL * dz;
                        if (lx < 0 || lz < 0 || lx >= w || lz >= h) break;
                        const int max_r = max_gap + 1 - dL;
                        if (max_r <= 0) break;

                        for (const rcSpan* sL = g.solid->spans[lx + lz * w]; sL; sL = sL->next) {
                            if (sL->area == RC_NULL_AREA) continue;
                            const int yL = static_cast<int>(sL->smax);
                            const int nextL = sL->next ? static_cast<int>(sL->next->smin) : RC_SPAN_MAX_HEIGHT;
                            if (nextL - yL < req_h) continue;
                            if (col_has_walkable_near(x, z, yL)) continue;

                            bool already_filled = false;
                            for (int fi = 0; fi < filled_cnt; ++fi) {
                                if (std::abs(filled_ys[fi] - yL) <= climb) {
                                    already_filled = true;
                                    break;
                                }
                            }
                            if (already_filled) continue;

                            int matched_yR = -1;
                            int matched_dR = 0;
                            for (int kr = 1; kr <= max_r; ++kr) {
                                const int rx = x + kr * dx;
                                const int rz = z + kr * dz;
                                if (rx < 0 || rz < 0 || rx >= w || rz >= h) break;
                                for (const rcSpan* sR = g.solid->spans[rx + rz * w]; sR; sR = sR->next) {
                                    if (sR->area == RC_NULL_AREA) continue;
                                    const int yR = static_cast<int>(sR->smax);
                                    if (std::abs(yR - yL) > climb) continue;
                                    const int nextR = sR->next ? static_cast<int>(sR->next->smin) : RC_SPAN_MAX_HEIGHT;
                                    if (nextR - yR >= req_h) {
                                        matched_yR = yR;
                                        matched_dR = kr;
                                        break;
                                    }
                                }
                                if (matched_yR >= 0) break;
                            }
                            if (matched_yR < 0) continue;

                            const int y_lo = std::min(yL, matched_yR);
                            const int y_hi = std::max(yL, matched_yR);
                            const int gap_cells = dL + matched_dR - 1;
                            const int need_h = gap_cells > 4 ? standing_req_h : req_h;
                            bool gap_clear = true;
                            for (int m = -dL + 1; m <= matched_dR - 1; ++m) {
                                if (!col_headroom_clear(x + m * dx, z + m * dz, y_lo, y_hi, need_h)) {
                                    gap_clear = false;
                                    break;
                                }
                            }
                            if (!gap_clear) continue;

                            const int y_mid = (yL + matched_yR) / 2;
                            const int smin = std::max(0, y_mid - 1);
                            fills.push_back(SeamSpan{
                                x,
                                z,
                                static_cast<uint16_t>(smin),
                                static_cast<uint16_t>(y_mid)
                            });
                            if (filled_cnt < 8) {
                                filled_ys[filled_cnt++] = y_mid;
                            }
                        }
                    }
                }
            }
        }
        for (const SeamSpan& f : fills) {
            rcAddSpan(&ctx, *g.solid, f.x, f.z, f.smin, f.smax, RC_WALKABLE_AREA, climb);
        }
    }

    rcFilterLedgeSpans(&ctx, rcfg.walkableHeight, rcfg.walkableClimb, *g.solid);
    rcFilterWalkableLowHeightSpans(&ctx, rcfg.walkableHeight, *g.solid);

    g.chf = rcAllocCompactHeightfield();
    if (!g.chf) return nullptr;
    if (!rcBuildCompactHeightfield(&ctx, rcfg.walkableHeight, rcfg.walkableClimb, *g.solid, *g.chf)) {
        return nullptr;
    }

    // Cull any fake walkable spans trapped inside solid PhysX `Geom::Box` OBB volumes in O(footprint).
    if (solid_boxes && solid_box_count > 0) {
        const int w = g.chf->width;
        const int h = g.chf->height;
        const float* bmin = g.chf->bmin;
        const float cs = g.chf->cs;
        const float ch = g.chf->ch;
        for (int bi = 0; bi < solid_box_count; ++bi) {
            const WfSolidBox& sb = solid_boxes[bi];
            const int x0 = std::max(0, static_cast<int>(std::floor((sb.aabb_lo[0] - bmin[0]) / cs)));
            const int x1 = std::min(w - 1, static_cast<int>(std::ceil((sb.aabb_hi[0] - bmin[0]) / cs)));
            const int z0 = std::max(0, static_cast<int>(std::floor((sb.aabb_lo[2] - bmin[2]) / cs)));
            const int z1 = std::min(h - 1, static_cast<int>(std::ceil((sb.aabb_hi[2] - bmin[2]) / cs)));
            for (int cz = z0; cz <= z1; ++cz) {
                const float wz = bmin[2] + (cz + 0.5f) * cs;
                for (int cx = x0; cx <= x1; ++cx) {
                    const float wx = bmin[0] + (cx + 0.5f) * cs;
                    const rcCompactCell& c = g.chf->cells[cx + cz * w];
                    for (int si = static_cast<int>(c.index), ni = static_cast<int>(c.index + c.count); si < ni; ++si) {
                        if (g.chf->areas[si] == RC_NULL_AREA) continue;
                        const float wy = bmin[1] + g.chf->spans[si].y * ch + 0.55f;
                        if (wy < sb.aabb_lo[1] || wy > sb.aabb_hi[1]) continue;
                        const float dx = wx - sb.center[0];
                        const float dy = wy - sb.center[1];
                        const float dz = wz - sb.center[2];
                        const float lx = std::fabs(dx * sb.axis_x[0] + dy * sb.axis_x[1] + dz * sb.axis_x[2]);
                        if (lx >= sb.half[0]) continue;
                        const float ly = std::fabs(dx * sb.axis_y[0] + dy * sb.axis_y[1] + dz * sb.axis_y[2]);
                        if (ly >= sb.half[1]) continue;
                        const float lz = std::fabs(dx * sb.axis_z[0] + dy * sb.axis_z[1] + dz * sb.axis_z[2]);
                        if (lz >= sb.half[2]) continue;
                        g.chf->areas[si] = RC_NULL_AREA;
                    }
                }
            }
        }
    }

    if (solid_convexes && solid_convex_count > 0) {
        const int w = g.chf->width;
        const int h = g.chf->height;
        const float* bmin = g.chf->bmin;
        const float cs = g.chf->cs;
        const float ch = g.chf->ch;
        for (int ci = 0; ci < solid_convex_count; ++ci) {
            const WfSolidConvex& sc = solid_convexes[ci];
            if (sc.plane_count < 4) continue;
            const int pc = sc.plane_count > WF_SOLID_CONVEX_MAX_PLANES ? WF_SOLID_CONVEX_MAX_PLANES : sc.plane_count;
            const int x0 = std::max(0, static_cast<int>(std::floor((sc.aabb_lo[0] - bmin[0]) / cs)));
            const int x1 = std::min(w - 1, static_cast<int>(std::ceil((sc.aabb_hi[0] - bmin[0]) / cs)));
            const int z0 = std::max(0, static_cast<int>(std::floor((sc.aabb_lo[2] - bmin[2]) / cs)));
            const int z1 = std::min(h - 1, static_cast<int>(std::ceil((sc.aabb_hi[2] - bmin[2]) / cs)));
            for (int cz = z0; cz <= z1; ++cz) {
                const float wz = bmin[2] + (cz + 0.5f) * cs;
                for (int cx = x0; cx <= x1; ++cx) {
                    const float wx = bmin[0] + (cx + 0.5f) * cs;
                    const rcCompactCell& c = g.chf->cells[cx + cz * w];
                    for (int si = static_cast<int>(c.index), ni = static_cast<int>(c.index + c.count); si < ni; ++si) {
                        if (g.chf->areas[si] == RC_NULL_AREA) continue;
                        const float wy = bmin[1] + g.chf->spans[si].y * ch + 0.55f;
                        if (wy < sc.aabb_lo[1] || wy > sc.aabb_hi[1]) continue;
                        bool inside = true;
                        for (int pi = 0; pi < pc; ++pi) {
                            const float* pl = sc.planes[pi];
                            if (pl[0] * wx + pl[1] * wy + pl[2] * wz + pl[3] >= 0.0f) {
                                inside = false;
                                break;
                            }
                        }
                        if (inside) {
                            g.chf->areas[si] = RC_NULL_AREA;
                        }
                    }
                }
            }
        }
    }

    if (!rcErodeWalkableArea(&ctx, rcfg.walkableRadius, *g.chf)) {
        return nullptr;
    }

    // Build medial-axis distance field before tagging crouch zones so `chf->dist` measures true
    // lateral clearance to walls/ledges rather than low-ceiling transitions.
    if (!rcBuildDistanceField(&ctx, *g.chf)) {
        return nullptr;
    }

    // Penalize crouch-only spans (< 1.75 m headroom) so Detour stays in standing hallways and
    // avoids ducking under stair wedges/slanted walls while keeping mandatory low vents connected.
    const int standing_h = static_cast<int>(std::ceil(1.75f / rcfg.ch));
    if (standing_h > rcfg.walkableHeight) {
        for (int i = 0; i < g.chf->spanCount; ++i) {
            if (g.chf->areas[i] == RC_WALKABLE_AREA && g.chf->spans[i].h < standing_h) {
                g.chf->areas[i] = WF_AREA_LOW_CEIL;
            }
        }
    }

    // Tag remaining standing spans by local corridor half-width via morphological opening on
    // `chf->dist` (`>= 1.5 m` clearance / `>= 3.0 m` width -> `WF_AREA_WIDE`, `< 0.9 m` / `< 1.8 m`
    // -> `WF_AREA_NARROW`) while preserving `WF_AREA_LOW_CEIL` and `RC_NULL_AREA`.
    if (g.chf->dist && g.chf->spanCount > 0) {
        const float radius_offset = static_cast<float>(rcfg.walkableRadius) + 1.5f;
        const float wide_raw = (1.5f / rcfg.cs - radius_offset) * 2.0f;
        const float walk_raw = (0.9f / rcfg.cs - radius_offset) * 2.0f;
        const uint16_t wide_seed = static_cast<uint16_t>(std::max(0, static_cast<int>(std::ceil(wide_raw))));
        const uint16_t walk_seed = static_cast<uint16_t>(std::max(0, static_cast<int>(std::ceil(walk_raw))));
        // +1 chamfer unit compensates for `boxBlur`'s -1 ridge drop so wide rooms reach their walls.
        const uint16_t wide_dilate = static_cast<uint16_t>(wide_seed + 1);
        const uint16_t walk_dilate = static_cast<uint16_t>(walk_seed + 1);

        std::vector<uint8_t> wide_mask;
        std::vector<uint8_t> walk_mask;
        compute_clearance_opening_mask(*g.chf, wide_seed, wide_dilate, wide_mask);
        compute_clearance_opening_mask(*g.chf, walk_seed, walk_dilate, walk_mask);

        for (int i = 0; i < g.chf->spanCount; ++i) {
            if (g.chf->areas[i] != RC_WALKABLE_AREA) continue;
            if (wide_mask[i]) {
                g.chf->areas[i] = WF_AREA_WIDE;
            } else if (!walk_mask[i]) {
                g.chf->areas[i] = WF_AREA_NARROW;
            }
        }
    }

    if (!rcBuildRegionsMonotone(&ctx, *g.chf, rcfg.borderSize, rcfg.minRegionArea, rcfg.mergeRegionArea)) {
        return nullptr;
    }

    g.cset = rcAllocContourSet();
    if (!g.cset) return nullptr;
    if (!rcBuildContours(&ctx, *g.chf, rcfg.maxSimplificationError, rcfg.maxEdgeLen, *g.cset)) {
        return nullptr;
    }
    if (g.cset->nconts == 0) {
        return nullptr;
    }

    g.pmesh = rcAllocPolyMesh();
    if (!g.pmesh) return nullptr;
    if (!rcBuildPolyMesh(&ctx, *g.cset, rcfg.maxVertsPerPoly, *g.pmesh)) {
        return nullptr;
    }
    if (g.pmesh->npolys == 0 || g.pmesh->nverts == 0) {
        return nullptr;
    }

    g.dmesh = rcAllocPolyMeshDetail();
    if (!g.dmesh) return nullptr;
    if (!rcBuildPolyMeshDetail(
        &ctx,
        *g.pmesh,
        *g.chf,
        rcfg.detailSampleDist,
        rcfg.detailSampleMaxError,
        *g.dmesh
    )) {
        return nullptr;
    }

    for (int i = 0; i < g.pmesh->npolys; ++i) {
        if (g.pmesh->areas[i] == RC_WALKABLE_AREA) {
            g.pmesh->areas[i] = WF_AREA_WALKABLE;
            g.pmesh->flags[i] = WF_POLYFLAGS_WALK;
        } else if (g.pmesh->areas[i] == WF_AREA_LOW_CEIL ||
                   g.pmesh->areas[i] == WF_AREA_WIDE ||
                   g.pmesh->areas[i] == WF_AREA_NARROW) {
            g.pmesh->flags[i] = WF_POLYFLAGS_WALK;
        }
    }

    WfTilePolyMesh* out = new WfTilePolyMesh();
    out->tx = tx;
    out->tz = tz;
    out->cs = rcfg.cs;
    out->ch = rcfg.ch;
    out->agent_height_m = cfg->agent_height_m;
    out->agent_radius_m = cfg->agent_radius_m;
    out->agent_max_climb_m = cfg->agent_max_climb_m;
    out->pmesh = g.pmesh;
    out->dmesh = g.dmesh;
    g.pmesh = nullptr;
    g.dmesh = nullptr;
    return out;
}

} // namespace

extern "C" {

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
) {
    if (!out_base_data || !out_base_size) {
        return nullptr;
    }
    *out_base_data = nullptr;
    *out_base_size = 0;

    WfTilePolyMesh* pm = bake_tile_polymesh_internal(
        tx, tz, bounds_lo, bounds_hi, verts, vert_count, tris, tri_count, cfg,
        solid_boxes, solid_box_count, solid_convexes, solid_convex_count
    );
    if (!pm) {
        return nullptr;
    }
    if (!build_tile_data_internal(*pm, nullptr, 0, out_base_data, out_base_size)) {
        delete pm;
        return nullptr;
    }
    return pm;
}

int wf_polymesh_build_tile_data(
    const WfTilePolyMesh* pm,
    const WfOffMeshLink* links,
    int32_t link_count,
    uint8_t** out_data,
    int32_t* out_size
) {
    if (!pm) {
        return 0;
    }
    return build_tile_data_internal(*pm, links, link_count, out_data, out_size);
}

void wf_free_tile_polymesh(WfTilePolyMesh* pm) {
    delete pm;
}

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
) {
    if (!out_data || !out_size) {
        return 0;
    }
    *out_data = nullptr;
    *out_size = 0;

    WfTilePolyMesh* pm = bake_tile_polymesh_internal(
        tx, tz, bounds_lo, bounds_hi, verts, vert_count, tris, tri_count, cfg, nullptr, 0, nullptr, 0
    );
    if (!pm) {
        return 0;
    }
    const int ok = build_tile_data_internal(*pm, links, link_count, out_data, out_size);
    delete pm;
    return ok;
}

void wf_free_tile_data(uint8_t* data) {
    if (data) {
        dtFree(data);
    }
}

WfNavMesh* wf_navmesh_create(
    const float origin[3],
    float tile_size_m,
    int32_t max_tiles,
    int32_t max_polys
) {
    if (!origin || tile_size_m <= 0.0f || max_tiles <= 0 || max_polys <= 0) {
        return nullptr;
    }

    dtNavMesh* mesh = dtAllocNavMesh();
    if (!mesh) return nullptr;

    dtNavMeshParams params;
    std::memset(&params, 0, sizeof(params));
    dtVcopy(params.orig, origin);
    params.tileWidth = tile_size_m;
    params.tileHeight = tile_size_m;
    params.maxTiles = max_tiles;
    params.maxPolys = max_polys;

    if (dtStatusFailed(mesh->init(&params))) {
        dtFreeNavMesh(mesh);
        return nullptr;
    }

    WfNavMesh* wrap = new WfNavMesh();
    wrap->mesh = mesh;
    return wrap;
}

void wf_navmesh_destroy(WfNavMesh* nav) {
    if (!nav) return;
    if (nav->mesh) {
        dtFreeNavMesh(nav->mesh);
    }
    delete nav;
}

WfNavMeshQuery* wf_query_create(const WfNavMesh* nav, int32_t max_nodes) {
    if (!nav || !nav->mesh || max_nodes <= 0) return nullptr;
    dtNavMeshQuery* q = dtAllocNavMeshQuery();
    if (!q) return nullptr;
    if (dtStatusFailed(q->init(nav->mesh, max_nodes))) {
        dtFreeNavMeshQuery(q);
        return nullptr;
    }
    WfNavMeshQuery* wrap = new WfNavMeshQuery();
    wrap->query = q;
    return wrap;
}

void wf_query_destroy(WfNavMeshQuery* query) {
    if (!query) return;
    if (query->query) {
        dtFreeNavMeshQuery(query->query);
    }
    delete query;
}

int wf_navmesh_add_tile(WfNavMesh* nav, const uint8_t* data, int32_t data_size) {
    if (!nav || !nav->mesh || !data || data_size < static_cast<int32_t>(sizeof(dtMeshHeader))) {
        return 0;
    }

    dtMeshHeader hdr;
    std::memcpy(&hdr, data, sizeof(dtMeshHeader));
    dtTileRef existing = nav->mesh->getTileRefAt(hdr.x, hdr.y, hdr.layer);
    if (existing != 0) {
        nav->mesh->removeTile(existing, nullptr, nullptr);
    }

    unsigned char* copy = static_cast<unsigned char*>(dtAlloc(static_cast<size_t>(data_size), DT_ALLOC_PERM));
    if (!copy) return 0;
    std::memcpy(copy, data, static_cast<size_t>(data_size));

    dtStatus status = nav->mesh->addTile(copy, data_size, DT_TILE_FREE_DATA, 0, nullptr);
    if (dtStatusFailed(status)) {
        dtFree(copy);
        return 0;
    }
    return 1;
}

int wf_navmesh_remove_tile(WfNavMesh* nav, int32_t tx, int32_t tz) {
    if (!nav || !nav->mesh) return 0;
    dtTileRef ref = nav->mesh->getTileRefAt(tx, tz, 0);
    if (ref == 0) return 0;
    return dtStatusSucceed(nav->mesh->removeTile(ref, nullptr, nullptr)) ? 1 : 0;
}

int wf_navmesh_has_tile_at(const WfNavMesh* nav, const float pos[3]) {
    if (!nav || !nav->mesh || !pos) return 0;
    int tx = 0;
    int tz = 0;
    nav->mesh->calcTileLoc(pos, &tx, &tz);
    return nav->mesh->getTileAt(tx, tz, 0) != nullptr ? 1 : 0;
}

void wf_navmesh_mark_box_area(
    WfNavMesh* nav,
    WfNavMeshQuery* query,
    const float lo[3],
    const float hi[3],
    uint8_t area
) {
    if (!nav || !nav->mesh || !query || !query->query || !lo || !hi) return;

    float center[3];
    float halfExtents[3];
    for (int i = 0; i < 3; ++i) {
        center[i] = 0.5f * (lo[i] + hi[i]);
        halfExtents[i] = std::fmax(0.5f * std::fabs(hi[i] - lo[i]), 0.05f);
    }

    dtQueryFilter filter;
    filter.setIncludeFlags(WF_POLYFLAGS_ALL);
    filter.setExcludeFlags(0);

    constexpr int MAX_POLYS = 1024;
    dtPolyRef polys[MAX_POLYS];
    int polyCount = 0;
    dtStatus st = query->query->queryPolygons(center, halfExtents, &filter, polys, &polyCount, MAX_POLYS);
    if (dtStatusFailed(st)) return;

    for (int i = 0; i < polyCount; ++i) {
        nav->mesh->setPolyArea(polys[i], area);
    }
}

int32_t wf_navmesh_export_tile_borders(
    const WfNavMesh* nav,
    int32_t tx,
    int32_t tz,
    WfBorderEdge* out_edges,
    int32_t cap
) {
    if (!nav || !nav->mesh) return 0;
    const dtMeshTile* tile = nav->mesh->getTileAt(tx, tz, 0);
    if (!tile || !tile->header) return 0;

    const dtPolyRef base = nav->mesh->getPolyRefBase(tile);
    int32_t total = 0;

    for (int i = 0; i < tile->header->polyCount; ++i) {
        const dtPoly* poly = &tile->polys[i];
        if (poly->getType() == DT_POLYTYPE_OFFMESH_CONNECTION) continue;
        const int nv = poly->vertCount;
        if (nv < 3) continue;

        float cx = 0.0f;
        float cz = 0.0f;
        for (int v = 0; v < nv; ++v) {
            const float* pt = &tile->verts[poly->verts[v] * 3];
            cx += pt[0];
            cz += pt[2];
        }
        cx /= static_cast<float>(nv);
        cz /= static_cast<float>(nv);

        const dtPolyRef polyRef = base | static_cast<dtPolyRef>(i);

        for (int j = 0; j < nv; ++j) {
            // Non-portal open boundary edge
            if (poly->neis[j] != 0) continue;

            const float* va = &tile->verts[poly->verts[j] * 3];
            const float* vb = &tile->verts[poly->verts[(j + 1) % nv] * 3];
            const float dx = vb[0] - va[0];
            const float dz = vb[2] - va[2];
            const float len = std::hypot(dx, dz);
            if (len < 1e-4f) continue;

            float nx = dz / len;
            float nz = -dx / len;
            const float mx = 0.5f * (va[0] + vb[0]);
            const float mz = 0.5f * (va[2] + vb[2]);
            if (nx * (mx - cx) + nz * (mz - cz) < 0.0f) {
                nx = -nx;
                nz = -nz;
            }

            if (out_edges && total < cap) {
                WfBorderEdge& e = out_edges[total];
                dtVcopy(e.a, va);
                dtVcopy(e.b, vb);
                e.outward_xz[0] = nx;
                e.outward_xz[1] = nz;
                e.poly_ref = static_cast<uint64_t>(polyRef);
            }
            ++total;
        }
    }

    return total;
}

int32_t wf_navmesh_export_tile_polys(
    const WfNavMesh* nav,
    int32_t tx,
    int32_t tz,
    WfNavPoly* out_polys,
    int32_t cap
) {
    if (!nav || !nav->mesh) return 0;
    const dtMeshTile* tile = nav->mesh->getTileAt(tx, tz, 0);
    if (!tile || !tile->header) return 0;

    const dtPolyRef base = nav->mesh->getPolyRefBase(tile);
    int32_t total = 0;

    for (int i = 0; i < tile->header->polyCount; ++i) {
        const dtPoly* poly = &tile->polys[i];
        if (poly->getType() == DT_POLYTYPE_OFFMESH_CONNECTION) continue;
        const int nv = poly->vertCount;
        if (nv < 3 || nv > 6) continue;

        if (out_polys && total < cap) {
            WfNavPoly& dst = out_polys[total];
            std::memset(&dst, 0, sizeof(dst));
            dst.vert_count = static_cast<uint8_t>(nv);
            dst.area = poly->getArea();
            dst.poly_ref = static_cast<uint64_t>(base | static_cast<dtPolyRef>(i));
            for (int v = 0; v < nv; ++v) {
                const float* pt = &tile->verts[poly->verts[v] * 3];
                dst.verts[v][0] = pt[0];
                dst.verts[v][1] = pt[1];
                dst.verts[v][2] = pt[2];
            }
        }
        ++total;
    }

    return total;
}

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
) {
    if (out_reached_goal) *out_reached_goal = 0;
    if (!nav || !nav->mesh || !query || !query->query || !start || !goal || !out_steps || max_steps <= 0) {
        return 0;
    }

    WfQueryFilter filter(cost_cb, cost_user_data);

    const float halfExtents[3] = { 4.0f, 6.0f, 4.0f };
    dtPolyRef startRef = 0;
    dtPolyRef endRef = 0;
    float nearestStart[3] = { 0.0f, 0.0f, 0.0f };
    float nearestGoal[3] = { 0.0f, 0.0f, 0.0f };

    if (dtStatusFailed(query->query->findNearestPoly(start, halfExtents, &filter, &startRef, nearestStart)) ||
        startRef == 0) {
        return 0;
    }
    if (dtStatusFailed(query->query->findNearestPoly(goal, halfExtents, &filter, &endRef, nearestGoal)) ||
        endRef == 0) {
        return 0;
    }

    constexpr int MAX_POLYS = 1024;
    dtPolyRef polys[MAX_POLYS];
    int polyCount = 0;

    dtStatus pathStatus = query->query->findPath(
        startRef,
        endRef,
        nearestStart,
        nearestGoal,
        &filter,
        polys,
        &polyCount,
        MAX_POLYS
    );
    if (dtStatusFailed(pathStatus) || polyCount <= 0) {
        return 0;
    }

    const bool reachedGoal = (polys[polyCount - 1] == endRef) && !dtStatusDetail(pathStatus, DT_PARTIAL_RESULT);
    if (out_reached_goal) {
        *out_reached_goal = reachedGoal ? 1 : 0;
    }

    float endPos[3];
    dtVcopy(endPos, nearestGoal);
    if (!reachedGoal) {
        query->query->closestPointOnPoly(polys[polyCount - 1], nearestGoal, endPos, nullptr);
    }

    const int cappedSteps = max_steps < MAX_POLYS ? max_steps : MAX_POLYS;
    std::vector<float> straightPts(static_cast<size_t>(cappedSteps) * 3);
    std::vector<unsigned char> straightFlags(static_cast<size_t>(cappedSteps));
    std::vector<dtPolyRef> straightRefs(static_cast<size_t>(cappedSteps));
    int straightCount = 0;

    dtStatus straightStatus = query->query->findStraightPath(
        nearestStart,
        endPos,
        polys,
        polyCount,
        straightPts.data(),
        straightFlags.data(),
        straightRefs.data(),
        &straightCount,
        cappedSteps,
        0
    );
    if (dtStatusFailed(straightStatus) || straightCount <= 0) {
        return 0;
    }

    for (int i = 0; i < straightCount; ++i) {
        WfStraightPathStep& step = out_steps[i];
        step.pos[0] = straightPts[static_cast<size_t>(i) * 3 + 0];
        step.pos[1] = straightPts[static_cast<size_t>(i) * 3 + 1];
        step.pos[2] = straightPts[static_cast<size_t>(i) * 3 + 2];
        const bool isOffmesh = (straightFlags[static_cast<size_t>(i)] & DT_STRAIGHTPATH_OFFMESH_CONNECTION) != 0;
        step.is_offmesh_link = isOffmesh ? 1 : 0;
        step.link_user_id = 0;

        if (isOffmesh && straightRefs[static_cast<size_t>(i)] != 0) {
            const dtMeshTile* tile = nullptr;
            const dtPoly* poly = nullptr;
            if (dtStatusSucceed(nav->mesh->getTileAndPolyByRef(straightRefs[static_cast<size_t>(i)], &tile, &poly)) &&
                tile && tile->header && poly && poly->getType() == DT_POLYTYPE_OFFMESH_CONNECTION) {
                const int polyIdx = static_cast<int>(poly - tile->polys);
                const int conIdx = polyIdx - tile->header->offMeshBase;
                if (conIdx >= 0 && conIdx < tile->header->offMeshConCount && tile->offMeshCons) {
                    step.link_user_id = tile->offMeshCons[conIdx].userId;
                }
            }
        }
    }

    return straightCount;
}

static bool extract_portal_points(
    const dtNavMesh* mesh,
    dtPolyRef fromRef,
    dtPolyRef toRef,
    WfCorridorPortal& out
) {
    const dtMeshTile* fromTile = nullptr;
    const dtPoly* fromPoly = nullptr;
    if (dtStatusFailed(mesh->getTileAndPolyByRef(fromRef, &fromTile, &fromPoly)) || !fromTile || !fromPoly) {
        return false;
    }
    const dtMeshTile* toTile = nullptr;
    const dtPoly* toPoly = nullptr;
    if (dtStatusFailed(mesh->getTileAndPolyByRef(toRef, &toTile, &toPoly)) || !toTile || !toPoly) {
        return false;
    }

    const dtLink* link = nullptr;
    for (unsigned int k = fromPoly->firstLink; k != DT_NULL_LINK; k = fromTile->links[k].next) {
        if (fromTile->links[k].ref == toRef) {
            link = &fromTile->links[k];
            break;
        }
    }
    if (!link) {
        return false;
    }

    out.area = toPoly->getArea();
    out.poly_ref = static_cast<uint64_t>(toRef);
    out.is_offmesh_link = 0;
    out.link_user_id = 0;

    if (fromPoly->getType() == DT_POLYTYPE_OFFMESH_CONNECTION) {
        const int v = static_cast<int>(link->edge);
        const float* pt = &fromTile->verts[fromPoly->verts[v] * 3];
        dtVcopy(out.left, pt);
        dtVcopy(out.right, pt);
        return true;
    }

    if (toPoly->getType() == DT_POLYTYPE_OFFMESH_CONNECTION) {
        for (unsigned int k = toPoly->firstLink; k != DT_NULL_LINK; k = toTile->links[k].next) {
            if (toTile->links[k].ref == fromRef) {
                const int v = static_cast<int>(toTile->links[k].edge);
                const float* pt = &toTile->verts[toPoly->verts[v] * 3];
                dtVcopy(out.left, pt);
                dtVcopy(out.right, pt);
                out.is_offmesh_link = 1;
                if (toTile->header && toTile->offMeshCons) {
                    const int polyIdx = static_cast<int>(toPoly - toTile->polys);
                    const int conIdx = polyIdx - toTile->header->offMeshBase;
                    if (conIdx >= 0 && conIdx < toTile->header->offMeshConCount) {
                        out.link_user_id = toTile->offMeshCons[conIdx].userId;
                    }
                }
                return true;
            }
        }
        return false;
    }

    const int v0 = fromPoly->verts[link->edge];
    const int v1 = fromPoly->verts[(link->edge + 1) % static_cast<int>(fromPoly->vertCount)];
    const float* p0 = &fromTile->verts[v0 * 3];
    const float* p1 = &fromTile->verts[v1 * 3];
    dtVcopy(out.left, p0);
    dtVcopy(out.right, p1);

    if (link->side != 0xff && (link->bmin != 0 || link->bmax != 255)) {
        const float s = 1.0f / 255.0f;
        const float tmin = static_cast<float>(link->bmin) * s;
        const float tmax = static_cast<float>(link->bmax) * s;
        dtVlerp(out.left, p0, p1, tmin);
        dtVlerp(out.right, p0, p1, tmax);
    }
    return true;
}

static bool find_nearest_poly_with_fallback(
    const dtNavMeshQuery* query,
    const float pos[3],
    const dtQueryFilter* filter,
    dtPolyRef* out_ref,
    float out_pt[3]
) {
    const float tight[3] = { 4.0f, 6.0f, 4.0f };
    if (dtStatusSucceed(query->findNearestPoly(pos, tight, filter, out_ref, out_pt)) && *out_ref != 0) {
        return true;
    }
    const float wide[3] = { 8.0f, 12.0f, 8.0f };
    return dtStatusSucceed(query->findNearestPoly(pos, wide, filter, out_ref, out_pt)) && *out_ref != 0;
}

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
) {
    if (out_reached_goal) *out_reached_goal = 0;
    if (out_poly_count) *out_poly_count = 0;
    if (!nav || !nav->mesh || !query || !query->query || !start || !goal ||
        !out_start_pos || !out_end_pos) {
        return -1;
    }

    WfQueryFilter filter(cost_cb, cost_user_data, dyn_boxes, dyn_box_count);

    dtPolyRef startRef = 0;
    dtPolyRef endRef = 0;
    float nearestStart[3] = { 0.0f, 0.0f, 0.0f };
    float nearestGoal[3] = { 0.0f, 0.0f, 0.0f };

    if (!find_nearest_poly_with_fallback(query->query, start, &filter, &startRef, nearestStart)) {
        return -1;
    }
    if (!find_nearest_poly_with_fallback(query->query, goal, &filter, &endRef, nearestGoal)) {
        return -1;
    }

    constexpr int MAX_POLYS = 1024;
    dtPolyRef polys[MAX_POLYS];
    int polyCount = 0;

    dtStatus pathStatus = query->query->findPath(
        startRef,
        endRef,
        nearestStart,
        nearestGoal,
        &filter,
        polys,
        &polyCount,
        MAX_POLYS
    );
    if (dtStatusFailed(pathStatus) || polyCount <= 0) {
        return -1;
    }

    const bool reachedGoal =
        (polys[polyCount - 1] == endRef) && !dtStatusDetail(pathStatus, DT_PARTIAL_RESULT);
    if (out_reached_goal) {
        *out_reached_goal = reachedGoal ? 1 : 0;
    }
    if (out_poly_count) {
        *out_poly_count = polyCount;
    }

    float endPos[3];
    dtVcopy(endPos, nearestGoal);
    if (!reachedGoal) {
        query->query->closestPointOnPoly(polys[polyCount - 1], nearestGoal, endPos, nullptr);
    }

    // Clamp endpoints to polygon boundaries matching findStraightPath semantics.
    if (dtStatusFailed(query->query->closestPointOnPolyBoundary(polys[0], nearestStart, out_start_pos))) {
        dtVcopy(out_start_pos, nearestStart);
    }
    if (dtStatusFailed(query->query->closestPointOnPolyBoundary(polys[polyCount - 1], endPos, out_end_pos))) {
        dtVcopy(out_end_pos, endPos);
    }

    int32_t written = 0;
    for (int i = 0; i + 1 < polyCount; ++i) {
        if (out_portals && written >= max_portals) {
            break;
        }
        WfCorridorPortal portal;
        std::memset(&portal, 0, sizeof(portal));
        if (!extract_portal_points(nav->mesh, polys[i], polys[i + 1], portal)) {
            // Clamp end to the last valid polygon if a portal is broken.
            query->query->closestPointOnPolyBoundary(polys[i], endPos, out_end_pos);
            if (out_reached_goal) *out_reached_goal = 0;
            break;
        }
        if (out_portals) {
            out_portals[written] = portal;
        }
        ++written;
    }

    return written;
}

int wf_navmesh_move_along_surface(
    const WfNavMesh* nav,
    WfNavMeshQuery* query,
    const float start[3],
    const float target[3],
    float out_pos[3]
) {
    if (!nav || !nav->mesh || !query || !query->query || !start || !target || !out_pos) {
        return 0;
    }
    if (!wf_navmesh_has_tile_at(nav, start)) {
        return 0;
    }

    WfQueryFilter filter(nullptr, nullptr);
    filter.setIncludeFlags(WF_POLYFLAGS_WALK);

    const float halfExtents[3] = { 4.0f, 6.0f, 4.0f };
    dtPolyRef startRef = 0;
    float nearestStart[3] = { 0.0f, 0.0f, 0.0f };
    if (dtStatusFailed(query->query->findNearestPoly(start, halfExtents, &filter, &startRef, nearestStart)) ||
        startRef == 0) {
        return 0;
    }

    constexpr int MAX_VISITED = 64;
    dtPolyRef visited[MAX_VISITED];
    int visitedCount = 0;
    float resultPos[3] = { 0.0f, 0.0f, 0.0f };
    dtStatus st = query->query->moveAlongSurface(
        startRef,
        nearestStart,
        target,
        &filter,
        resultPos,
        visited,
        &visitedCount,
        MAX_VISITED
    );
    if (dtStatusFailed(st)) {
        return 0;
    }

    if (visitedCount > 0) {
        float h = resultPos[1];
        if (dtStatusSucceed(query->query->getPolyHeight(visited[visitedCount - 1], resultPos, &h))) {
            resultPos[1] = h;
        }
    }

    dtVcopy(out_pos, resultPos);
    return 1;
}

} // extern "C"
