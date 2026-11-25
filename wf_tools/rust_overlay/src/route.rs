//! Порядок обхода точек (открытый путь от игрока) и базис радара по матрице камеры.
//!
//! Метрика расстояния подаётся матрицей `d`, где узел 0 — старт, узлы 1..=n — точки. Сейчас её строит
//! вызывающий по прямым в 3D (навмеш игры не декодирован, обход стен не проверен); подмена метрики
//! на путь по навмешу не требует правок планировщика.

#[cfg(test)]
/// Матрица прямых 3D-расстояний: узел 0 = `start`, дальше `pts` по порядку.
pub fn straight_matrix(start: [f32; 3], pts: &[[f32; 3]]) -> Vec<Vec<f32>> {
    let nodes: Vec<[f32; 3]> = std::iter::once(start).chain(pts.iter().copied()).collect();
    nodes.iter().map(|a| nodes.iter().map(|b|
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()).collect()).collect()
}

fn path_len(d: &[Vec<f32>], path: &[usize]) -> f32 { path.windows(2).map(|w| d[w[0]][w[1]]).sum() }

/// Жадный ближайший сосед + 2-opt для открытого пути с фиксированным стартом. Возвращает индексы точек
/// (0-based, без старта) в порядке обхода. Не оптимум (TSP NP-трудна), но для десятков точек близко к нему.
pub fn plan(d: &[Vec<f32>]) -> Vec<usize> {
    let n = d.len().saturating_sub(1);
    let mut path = vec![0usize];
    let mut left: Vec<usize> = (1..=n).collect();
    while !left.is_empty() {
        let last = *path.last().unwrap();
        let (k, _) = left.iter().enumerate().min_by(|a, b| d[last][*a.1].total_cmp(&d[last][*b.1])).unwrap();
        path.push(left.swap_remove(k));
    }
    for _ in 0..100 {
        let mut improved = false;
        for i in 1..path.len() {
            for j in i + 1..path.len() {
                let (a, b, c) = (path[i - 1], path[i], path[j]);
                // Разворот path[i..=j]: ребро (a,b) заменяется на (a,c); у открытого конца второго ребра нет.
                let delta = d[a][c] - d[a][b] + path.get(j + 1).map_or(0.0, |&e| d[b][e] - d[c][e]);
                if delta < -1e-4 { path[i..=j].reverse(); improved = true; }
            }
        }
        if !improved { break; }
    }
    path[1..].iter().map(|v| v - 1).collect()
}

/// Длина маршрута от старта по порядку `order` (индексы точек).
pub fn length(d: &[Vec<f32>], order: &[usize]) -> f32 {
    let path: Vec<usize> = std::iter::once(0).chain(order.iter().map(|i| i + 1)).collect();
    path_len(d, &path)
}

/// Единичные горизонтальные векторы (вправо, вперёд) в мировых XZ из матрицы вид-проекция камеры.
/// clip = p·M, поэтому градиент clip_x даёт «вправо» (m0, m8), градиент глубины w даёт «вперёд» (m3, m11);
/// знак и ручность осей мира не предполагаются. None, если камера смотрит почти вертикально.
pub fn radar_basis(m: &[f32; 16]) -> Option<([f32; 2], [f32; 2])> {
    let unit = |v: [f32; 2]| { let l = v[0].hypot(v[1]); (l > 1e-4).then(|| [v[0] / l, v[1] / l]) };
    Some((unit([m[0], m[8]])?, unit([m[3], m[11]])?))
}

/// Смещение `d` (x, z) относительно игрока → координаты радара: x вправо, y вверх (вперёд по камере).
pub fn to_radar(basis: ([f32; 2], [f32; 2]), dx: f32, dz: f32) -> [f32; 2] {
    [dx * basis.0[0] + dz * basis.0[1], dx * basis.1[0] + dz * basis.1[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(v: &[(f32, f32)]) -> Vec<[f32; 3]> { v.iter().map(|&(x, z)| [x, 0.0, z]).collect() }

    #[test]
    fn collinear_points_are_visited_in_distance_order() {
        let p = pts(&[(30.0, 0.0), (10.0, 0.0), (20.0, 0.0)]);
        let d = straight_matrix([0.0; 3], &p);
        assert_eq!(plan(&d), vec![1, 2, 0]);
        assert!((length(&d, &plan(&d)) - 30.0).abs() < 1e-3);
    }

    #[test]
    fn two_opt_fixes_a_crossing_path() {
        // Ближайший сосед от (0,0) идёт в (1,0) и затем делает длинный прыжок; оптимум — обход по кругу.
        let p = pts(&[(1.0, 0.0), (0.0, 3.0), (3.0, 3.0), (3.0, 0.0)]);
        let d = straight_matrix([0.0; 3], &p);
        let best = (0..4).flat_map(|a| (0..4).map(move |b| (a, b))).filter(|(a, b)| a != b)
            .flat_map(|(a, b)| (0..4).filter(move |c| *c != a && *c != b).map(move |c| (a, b, c)))
            .map(|(a, b, c)| { let dd = (0..4).find(|x| ![a, b, c].contains(x)).unwrap(); length(&d, &[a, b, c, dd]) })
            .fold(f32::MAX, f32::min);
        assert!((length(&d, &plan(&d)) - best).abs() < 1e-3);
    }

    #[test]
    fn empty_and_single_inputs() {
        assert!(plan(&straight_matrix([0.0; 3], &[])).is_empty());
        assert_eq!(plan(&straight_matrix([0.0; 3], &pts(&[(5.0, 5.0)]))), vec![0]);
    }

    #[test]
    fn radar_follows_camera_yaw() {
        // Камера смотрит вдоль +Z (вперёд = (0,1) в XZ), вправо = +X: матрица, у которой m0=1, m11=1.
        let mut m = [0.0f32; 16];
        m[0] = 1.0; m[11] = 1.0;
        let b = radar_basis(&m).unwrap();
        assert_eq!(to_radar(b, 0.0, 5.0), [0.0, 5.0]); // впереди → вверх
        assert_eq!(to_radar(b, 5.0, 0.0), [5.0, 0.0]); // справа → вправо
        // Поворот камеры на 90°: вперёд = +X, вправо = -Z. Тот же объект (0,5) теперь слева.
        let mut r = [0.0f32; 16];
        r[8] = -1.0; r[3] = 1.0;
        let b = radar_basis(&r).unwrap();
        assert_eq!(to_radar(b, 5.0, 0.0), [0.0, 5.0]);
        assert_eq!(to_radar(b, 0.0, 5.0), [-5.0, 0.0]);
    }

    #[test]
    fn vertical_camera_has_no_basis() {
        let mut m = [0.0f32; 16];
        m[0] = 1.0; // нет горизонтальной составляющей «вперёд»
        assert!(radar_basis(&m).is_none());
    }
}
