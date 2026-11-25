import struct
import unittest

from nav_mesh_probe import decode_polygons, transform_point
from navmesh_path import mesh_graph, shortest_path


class NavigationTest(unittest.TestCase):
    def test_transform_and_polygon_bounds(self):
        matrix = (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 20, 30, 1)
        self.assertEqual(transform_point(matrix, (1, 2, 3)), (11, 22, 33))
        data = struct.pack("<10H", 0, 1, 2, 0xFFFF, 0xFFFF, 1, 2, 9, 0xFFFF, 0xFFFF)
        self.assertEqual(decode_polygons(data, 4), ([[0, 1, 2]], 1))

    def test_path_uses_shared_edges_and_rejects_disconnected_polygons(self):
        mesh = {"complete": True,
                "vertices_world": [(0, 0, 0), (1, 0, 0), (0, 0, 1), (1, 0, 1),
                                   (5, 0, 0), (6, 0, 0), (5, 0, 1)],
                "polygons": [[0, 1, 2], [1, 3, 2], [4, 5, 6]]}
        centers, graph = mesh_graph(mesh)
        self.assertEqual(shortest_path(centers, graph, 0, 1), [0, 1])
        self.assertIsNone(shortest_path(centers, graph, 0, 2))
        mesh["complete"] = False
        with self.assertRaises(ValueError):
            mesh_graph(mesh)


if __name__ == "__main__":
    unittest.main()
