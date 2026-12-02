from __future__ import annotations

import json
from collections import defaultdict

import numpy as np


def _simplify_ring(ring: list[list[int]]) -> list[list[int]]:
    """Remove collinear intermediate vertices from a closed integer grid ring."""
    if len(ring) <= 4:
        return ring
    pts = ring[:-1]  # drop closing duplicate
    n = len(pts)
    kept: list[list[int]] = []
    for i in range(n):
        prev_pt = pts[(i - 1) % n]
        curr_pt = pts[i]
        next_pt = pts[(i + 1) % n]
        dx1, dy1 = curr_pt[0] - prev_pt[0], curr_pt[1] - prev_pt[1]
        dx2, dy2 = next_pt[0] - curr_pt[0], next_pt[1] - curr_pt[1]
        if dx1 * dy2 != dy1 * dx2:
            kept.append(curr_pt)
    if len(kept) < 3:
        return ring
    # Normalize start vertex to top-left-most (min y, then min x) for deterministic output
    start_idx = min(range(len(kept)), key=lambda idx: (kept[idx][1], kept[idx][0]))
    kept = kept[start_idx:] + kept[:start_idx]
    kept.append(kept[0])
    return kept


def _signed_area(ring: list[list[int]]) -> float:
    area = 0.0
    for i in range(len(ring) - 1):
        x1, y1 = ring[i]
        x2, y2 = ring[i + 1]
        area += (x1 * y2) - (x2 * y1)
    return area * 0.5


def _point_in_ring(x: float, y: float, ring: list[list[int]]) -> bool:
    inside = False
    for i in range(len(ring) - 1):
        x1, y1 = ring[i]
        x2, y2 = ring[i + 1]
        if (y1 > y) != (y2 > y):
            if x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
                inside = not inside
    return inside


def _point_line_dist_sq(pt: list[int], a: list[int], b: list[int]) -> float:
    dx = b[0] - a[0]
    dy = b[1] - a[1]
    if dx == 0 and dy == 0:
        return float((pt[0] - a[0]) ** 2 + (pt[1] - a[1]) ** 2)
    t = max(0.0, min(1.0, ((pt[0] - a[0]) * dx + (pt[1] - a[1]) * dy) / (dx * dx + dy * dy)))
    px = a[0] + t * dx
    py = a[1] + t * dy
    return (pt[0] - px) ** 2 + (pt[1] - py) ** 2


def _dp_simplify_open(pts: list[list[int]], tol_sq: float) -> list[list[int]]:
    if len(pts) <= 2:
        return pts
    stack = [(0, len(pts) - 1)]
    keep = [False] * len(pts)
    keep[0] = True
    keep[-1] = True
    while stack:
        start, end = stack.pop()
        if end <= start + 1:
            continue
        max_d = -1.0
        max_i = -1
        a, b = pts[start], pts[end]
        for i in range(start + 1, end):
            d = _point_line_dist_sq(pts[i], a, b)
            if d > max_d:
                max_d = d
                max_i = i
        if max_d > tol_sq and max_i != -1:
            keep[max_i] = True
            stack.append((start, max_i))
            stack.append((max_i, end))
    return [p for p, k in zip(pts, keep) if k]


def simplify_polygon_rings(
    rings: list[list[list[int]]],
    tolerance: float = 0.0,
    max_total_vertices: int = 1200,
) -> list[list[list[int]]]:
    """Simplify polygon rings using Douglas-Peucker and enforce a vertex cap (< 64 KB GeoJSON)."""
    def _simplify_one(ring: list[list[int]], tol: float) -> list[list[int]]:
        if tol <= 0 or len(ring) <= 5:
            return ring
        pts = ring[:-1]
        # Split closed ring at farthest point from pts[0] so simplification stays symmetric
        farthest = max(range(1, len(pts)), key=lambda i: (pts[i][0] - pts[0][0]) ** 2 + (pts[i][1] - pts[0][1]) ** 2)
        tol_sq = tol * tol
        part1 = _dp_simplify_open(pts[: farthest + 1], tol_sq)
        part2 = _dp_simplify_open(pts[farthest:] + [pts[0]], tol_sq)
        merged = part1[:-1] + part2[:-1]
        if len(merged) < 3:
            return ring
        merged.append(merged[0])
        return merged

    tol = max(0.0, float(tolerance))
    current = [_simplify_one(r, tol) for r in rings] if tol > 0 else [list(r) for r in rings]

    # Iteratively increase tolerance (and drop smallest holes if needed) until under vertex budget
    step_tol = max(tol, 1.0)
    for _ in range(10):
        total_v = sum(len(r) for r in current)
        if total_v <= max_total_vertices:
            break
        step_tol *= 1.8
        outer = _simplify_one(current[0], step_tol)
        holes = [h for h in (_simplify_one(r, step_tol) for r in current[1:]) if len(h) >= 4]
        # If holes alone push over budget, keep largest holes only
        if len(outer) + sum(len(h) for h in holes) > max_total_vertices and holes:
            holes.sort(key=lambda r: abs(_signed_area(r)), reverse=True)
            kept_holes = []
            budget = max(0, max_total_vertices - len(outer))
            for h in holes:
                if len(h) <= budget:
                    kept_holes.append(h)
                    budget -= len(h)
            holes = kept_holes
        current = [outer] + holes

    # Final fallback: bounding box of outer ring if still above cap
    if sum(len(r) for r in current) > max_total_vertices:
        xs = [p[0] for p in current[0]]
        ys = [p[1] for p in current[0]]
        min_x, max_x, min_y, max_y = min(xs), max(xs), min(ys), max(ys)
        return [[[min_x, min_y], [max_x, min_y], [max_x, max_y], [min_x, max_y], [min_x, min_y]]]
    return current


def trace_mask_polygons(
    binary_mask: np.ndarray,
    simplify_tolerance: float = 0.0,
    max_vertices_per_polygon: int = 1200,
) -> list[list[list[list[int]]]]:
    """Trace exact pixel-grid contour polygons (with holes) from a 2D boolean mask.

    Returns a list of GeoJSON Polygon coordinate arrays:
      [ [outer_ring, hole_ring_1, ...], ... ]
    where each ring is a closed list of [x, y] pixel-corner coordinates.
    """
    mask = np.asarray(binary_mask, dtype=bool)
    if mask.ndim != 2 or not mask.any():
        return []

    height, width = mask.shape
    padded = np.pad(mask, 1, mode="constant", constant_values=False)

    # Directed edges with interior on the right (clockwise in image coords y-down -> positive signed area)
    outgoing: dict[tuple[int, int], list[tuple[int, int]]] = defaultdict(list)

    # Top edges: pixel (r, c) is True, (r-1, c) is False -> edge (c, r) -> (c+1, r)
    ys, xs = np.nonzero(mask & ~padded[:-2, 1:-1])
    for r, c in zip(ys.tolist(), xs.tolist()):
        outgoing[(c, r)].append((c + 1, r))

    # Right edges: pixel (r, c) is True, (r, c+1) is False -> edge (c+1, r) -> (c+1, r+1)
    ys, xs = np.nonzero(mask & ~padded[1:-1, 2:])
    for r, c in zip(ys.tolist(), xs.tolist()):
        outgoing[(c + 1, r)].append((c + 1, r + 1))

    # Bottom edges: pixel (r, c) is True, (r+1, c) is False -> edge (c+1, r+1) -> (c, r+1)
    ys, xs = np.nonzero(mask & ~padded[2:, 1:-1])
    for r, c in zip(ys.tolist(), xs.tolist()):
        outgoing[(c + 1, r + 1)].append((c, r + 1))

    # Left edges: pixel (r, c) is True, (r, c-1) is False -> edge (c, r+1) -> (c, r)
    ys, xs = np.nonzero(mask & ~padded[1:-1, :-2])
    for r, c in zip(ys.tolist(), xs.tolist()):
        outgoing[(c, r + 1)].append((c, r))

    def _turn_priority(prev_pt: tuple[int, int], curr_pt: tuple[int, int], cand: tuple[int, int]) -> int:
        # Prefer right turn (keeps exterior contours tight at saddle corners)
        dx1, dy1 = curr_pt[0] - prev_pt[0], curr_pt[1] - prev_pt[1]
        dx2, dy2 = cand[0] - curr_pt[0], cand[1] - curr_pt[1]
        cross = dx1 * dy2 - dy1 * dx2
        dot = dx1 * dx2 + dy1 * dy2
        if cross > 0:
            return 0  # right turn in y-down coords
        if dot > 0:
            return 1  # straight
        return 2  # left turn

    rings: list[list[list[int]]] = []
    # Iterate deterministically over vertices
    for start in sorted(outgoing.keys(), key=lambda p: (p[1], p[0])):
        while outgoing[start]:
            nxt = outgoing[start].pop(0)
            ring = [[start[0], start[1]], [nxt[0], nxt[1]]]
            prev_pt, curr_pt = start, nxt
            while curr_pt != start:
                cands = outgoing[curr_pt]
                if len(cands) == 1:
                    chosen = cands.pop(0)
                else:
                    best_idx = min(
                        range(len(cands)),
                        key=lambda i: _turn_priority(prev_pt, curr_pt, cands[i]),
                    )
                    chosen = cands.pop(best_idx)
                ring.append([chosen[0], chosen[1]])
                prev_pt, curr_pt = curr_pt, chosen
            rings.append(_simplify_ring(ring))

    outers: list[tuple[float, list[list[int]]]] = []
    holes: list[list[list[int]]] = []
    for ring in rings:
        area = _signed_area(ring)
        if area > 0:
            outers.append((area, ring))
        elif area < 0:
            holes.append(ring)

    # Sort outer rings from largest to smallest, tie-break by top-left start vertex
    outers.sort(key=lambda item: (-item[0], item[1][0][1], item[1][0][0]))
    polygons: list[list[list[list[int]]]] = [[ring] for _, ring in outers]

    # Attach each hole to the smallest enclosing outer ring
    for hole in holes:
        hx, hy = hole[0][0] + 0.001, hole[0][1] + 0.001
        best_idx = None
        best_area = float("inf")
        for idx, (area, outer_ring) in enumerate(outers):
            if area < best_area and _point_in_ring(hx, hy, outer_ring):
                best_area = area
                best_idx = idx
        if best_idx is not None:
            polygons[best_idx].append(hole)

    if simplify_tolerance > 0 or any(sum(len(r) for r in poly) > max_vertices_per_polygon for poly in polygons):
        polygons = [
            simplify_polygon_rings(poly, tolerance=simplify_tolerance, max_total_vertices=max_vertices_per_polygon)
            for poly in polygons
        ]

    return polygons


def generate_boundary_vector(class_mask, classes, transform_to_crs):
    if transform_to_crs is None:
        return None
    try:
        from rasterio.features import shapes

        features = []
        for item in classes:
            binary = (class_mask == item.id).astype(np.uint8)
            for geometry, _ in shapes(binary, mask=binary.astype(bool), transform=transform_to_crs):
                features.append(
                    {
                        "type": "Feature",
                        "geometry": geometry,
                        "properties": {
                            "class_id": item.id,
                            "class_name": item.name,
                            "color": item.color,
                        },
                    }
                )
        return json.dumps({"type": "FeatureCollection", "features": features}) if features else None
    except ImportError:
        # Pure-NumPy fallback using affine transform_to_crs(x, y) if callable
        features = []
        for item in classes:
            binary = class_mask == item.id
            for poly_coords in trace_mask_polygons(binary):
                if callable(transform_to_crs):
                    transformed = [
                        [list(transform_to_crs(pt[0], pt[1])) for pt in ring]
                        for ring in poly_coords
                    ]
                else:
                    transformed = poly_coords
                features.append(
                    {
                        "type": "Feature",
                        "geometry": {"type": "Polygon", "coordinates": transformed},
                        "properties": {
                            "class_id": item.id,
                            "class_name": item.name,
                            "color": item.color,
                        },
                    }
                )
        return json.dumps({"type": "FeatureCollection", "features": features}) if features else None
