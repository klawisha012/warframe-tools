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

class WfQueryFilter final : public dtQueryFilter {
public:
    WfQueryFilter(WfLinkCostCallback cb, void* user_data)
        : m_cb(cb), m_user_data(user_data) {
        setIncludeFlags(WF_POLYFLAGS_ALL);
        setExcludeFlags(0);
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
        return dtQueryFilter::getCost(
            pa, pb,
            prevRef, prevTile, prevPoly,
            curRef, curTile, curPoly,
            nextRef, nextTile, nextPoly
        );
    }

private:
    WfLinkCostCallback m_cb;
    void* m_user_data;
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

} // namespace

struct WfNavMesh {
    dtNavMesh* mesh = nullptr;
};

struct WfNavMeshQuery {
    dtNavMeshQuery* query = nullptr;
};

extern "C" {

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
    if (!bounds_lo || !bounds_hi || !verts || !tris || !cfg || !out_data || !out_size) {
        return 0;
    }
    *out_data = nullptr;
    *out_size = 0;

    if (vert_count <= 0 || tri_count <= 0 || cfg->cell_size_m <= 0.0f || cfg->cell_height_m <= 0.0f) {
        return 0;
    }

    rcContext ctx(false);
    rcConfig rcfg;
    std::memset(&rcfg, 0, sizeof(rcfg));

    rcfg.cs = cfg->cell_size_m;
    rcfg.ch = cfg->cell_height_m;
    rcfg.walkableSlopeAngle = cfg->agent_max_slope_deg;
    // Floor on walkableHeight keeps 1.0 m crouch vents passable; ceil on walkableRadius enforces >= agent_radius_m clearance.
    rcfg.walkableHeight = std::max(1, static_cast<int>(std::floor(cfg->agent_height_m / rcfg.ch)));
    rcfg.walkableClimb = static_cast<int>(std::floor(cfg->agent_max_climb_m / rcfg.ch));
    rcfg.walkableRadius = cfg->agent_radius_m > 0.0f
        ? std::max(1, static_cast<int>(std::round(cfg->agent_radius_m / rcfg.cs)))
        : 0;
    rcfg.maxEdgeLen = static_cast<int>(12.0f / rcfg.cs);
    rcfg.maxSimplificationError = 1.3f;
    rcfg.minRegionArea = 4;
    rcfg.mergeRegionArea = 100;
    rcfg.maxVertsPerPoly = 6;
    rcfg.tileSize = static_cast<int>(std::round(cfg->tile_size_m / rcfg.cs));
    rcfg.borderSize = rcfg.walkableRadius + 3;
    rcfg.width = rcfg.tileSize + rcfg.borderSize * 2;
    rcfg.height = rcfg.tileSize + rcfg.borderSize * 2;
    rcfg.detailSampleDist = rcfg.cs * 6.0f < 0.9f ? 0.0f : rcfg.cs * 6.0f;
    rcfg.detailSampleMaxError = rcfg.ch * 1.0f;

    rcVcopy(rcfg.bmin, bounds_lo);
    rcVcopy(rcfg.bmax, bounds_hi);
    rcfg.bmin[0] -= rcfg.borderSize * rcfg.cs;
    rcfg.bmin[2] -= rcfg.borderSize * rcfg.cs;
    rcfg.bmax[0] += rcfg.borderSize * rcfg.cs;
    rcfg.bmax[2] += rcfg.borderSize * rcfg.cs;

    RcGuard g;
    g.solid = rcAllocHeightfield();
    if (!g.solid) return 0;
    if (!rcCreateHeightfield(&ctx, *g.solid, rcfg.width, rcfg.height, rcfg.bmin, rcfg.bmax, rcfg.cs, rcfg.ch)) {
        return 0;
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
        return 0;
    }

    rcFilterLowHangingWalkableObstacles(&ctx, rcfg.walkableClimb, *g.solid);
    rcFilterLedgeSpans(&ctx, rcfg.walkableHeight, rcfg.walkableClimb, *g.solid);
    rcFilterWalkableLowHeightSpans(&ctx, rcfg.walkableHeight, *g.solid);

    g.chf = rcAllocCompactHeightfield();
    if (!g.chf) return 0;
    if (!rcBuildCompactHeightfield(&ctx, rcfg.walkableHeight, rcfg.walkableClimb, *g.solid, *g.chf)) {
        return 0;
    }

    if (!rcErodeWalkableArea(&ctx, rcfg.walkableRadius, *g.chf)) {
        return 0;
    }

    if (!rcBuildDistanceField(&ctx, *g.chf)) {
        return 0;
    }

    if (!rcBuildRegions(&ctx, *g.chf, rcfg.borderSize, rcfg.minRegionArea, rcfg.mergeRegionArea)) {
        return 0;
    }

    g.cset = rcAllocContourSet();
    if (!g.cset) return 0;
    if (!rcBuildContours(&ctx, *g.chf, rcfg.maxSimplificationError, rcfg.maxEdgeLen, *g.cset)) {
        return 0;
    }
    if (g.cset->nconts == 0) {
        return 0;
    }

    g.pmesh = rcAllocPolyMesh();
    if (!g.pmesh) return 0;
    if (!rcBuildPolyMesh(&ctx, *g.cset, rcfg.maxVertsPerPoly, *g.pmesh)) {
        return 0;
    }
    if (g.pmesh->npolys == 0 || g.pmesh->nverts == 0) {
        return 0;
    }

    g.dmesh = rcAllocPolyMeshDetail();
    if (!g.dmesh) return 0;
    if (!rcBuildPolyMeshDetail(
        &ctx,
        *g.pmesh,
        *g.chf,
        rcfg.detailSampleDist,
        rcfg.detailSampleMaxError,
        *g.dmesh
    )) {
        return 0;
    }

    for (int i = 0; i < g.pmesh->npolys; ++i) {
        if (g.pmesh->areas[i] == RC_WALKABLE_AREA) {
            g.pmesh->areas[i] = WF_AREA_WALKABLE;
            g.pmesh->flags[i] = WF_POLYFLAGS_WALK;
        }
    }

    dtNavMeshCreateParams params;
    std::memset(&params, 0, sizeof(params));
    params.verts = g.pmesh->verts;
    params.vertCount = g.pmesh->nverts;
    params.polys = g.pmesh->polys;
    params.polyAreas = g.pmesh->areas;
    params.polyFlags = g.pmesh->flags;
    params.polyCount = g.pmesh->npolys;
    params.nvp = g.pmesh->nvp;
    params.detailMeshes = g.dmesh->meshes;
    params.detailVerts = g.dmesh->verts;
    params.detailVertsCount = g.dmesh->nverts;
    params.detailTris = g.dmesh->tris;
    params.detailTriCount = g.dmesh->ntris;
    params.walkableHeight = cfg->agent_height_m;
    params.walkableRadius = cfg->agent_radius_m;
    params.walkableClimb = cfg->agent_max_climb_m;
    params.tileX = tx;
    params.tileY = tz;
    params.tileLayer = 0;
    rcVcopy(params.bmin, g.pmesh->bmin);
    rcVcopy(params.bmax, g.pmesh->bmax);
    params.cs = rcfg.cs;
    params.ch = rcfg.ch;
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
            omRad.push_back(l.radius > 0.0f ? l.radius : std::fmax(cfg->agent_radius_m * 1.5f, 0.5f));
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

    constexpr int MAX_POLYS = 512;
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

    constexpr int MAX_POLYS = 512;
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

} // extern "C"
