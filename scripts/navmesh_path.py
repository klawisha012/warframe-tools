"""Experimental shortest path inside one completely decoded navigation mesh.

No cross-room connections or in-game minimap transform have been verified.
"""
import heapq
import math
from collections import defaultdict


def mesh_graph(mesh):
    if not mesh.get("complete"):
        raise ValueError("mesh contains undecoded polygons; path cannot be trusted")
    vertices = mesh["vertices_world"]
    polygons = mesh["polygons"]
    centers = [tuple(sum(vertices[index][k] for index in polygon) / len(polygon) for k in range(3))
               for polygon in polygons]
    edge_owners = defaultdict(list)
    for index, polygon in enumerate(polygons):
        for i, start in enumerate(polygon):
            end = polygon[(i + 1) % len(polygon)]
            edge_owners[tuple(sorted((start, end)))].append(index)
    graph = [[] for _ in polygons]
    for owners in edge_owners.values():
        if len(owners) != 2:
            continue
        a, b = owners
        weight = math.dist(centers[a], centers[b])
        graph[a].append((b, weight))
        graph[b].append((a, weight))
    return centers, graph


def shortest_path(centers, graph, start, goal):
    queue = [(math.dist(centers[start], centers[goal]), 0.0, start)]
    distance = {start: 0.0}
    previous = {}
    while queue:
        _, cost, node = heapq.heappop(queue)
        if cost != distance.get(node):
            continue
        if node == goal:
            result = [node]
            while node in previous:
                node = previous[node]
                result.append(node)
            return list(reversed(result))
        for neighbor, weight in graph[node]:
            candidate = cost + weight
            if candidate < distance.get(neighbor, math.inf):
                distance[neighbor] = candidate
                previous[neighbor] = node
                estimate = candidate + math.dist(centers[neighbor], centers[goal])
                heapq.heappush(queue, (estimate, candidate, neighbor))
    return None
