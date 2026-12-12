//! Deterministic first-fit cutting for homogeneous rods and rectangular blanks.
//! The first panel edge defines the stock length direction unless rotation is allowed.
use crate::{schema::DaskModel, validation::validate_dask_model};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StockSizes {
    pub rod_length_mm: f64,
    pub sheet_length_mm: f64,
    pub sheet_width_mm: f64,
    pub allow_panel_rotation: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Placement {
    pub part_id: String,
    pub stock_id: String,
    pub x_mm: f64,
    pub y_mm: f64,
    pub length_mm: f64,
    /// None for one-dimensional cuts.
    pub width_mm: Option<f64>,
    pub rotated: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Layout {
    pub stock: StockSizes,
    pub kerf_mm: f64,
    pub method: String,
    pub rods: usize,
    pub sheets: usize,
    pub placements: Vec<Placement>,
}

struct Blank {
    id: String,
    length: f64,
    width: Option<f64>,
}

fn pack(mut parts: Vec<Blank>, stock: StockSizes, kerf: f64) -> Result<Layout, String> {
    if !kerf.is_finite()
        || kerf < 0.0
        || [
            stock.rod_length_mm,
            stock.sheet_length_mm,
            stock.sheet_width_mm,
        ]
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0)
    {
        return Err("Invalid stock dimensions or kerf".into());
    }
    parts.sort_by(|a, b| b.length.total_cmp(&a.length).then(a.id.cmp(&b.id)));
    let mut placements = Vec::new();
    let mut rods: Vec<f64> = Vec::new();
    // Free rectangles are disjoint by construction. A split reserves one kerf between neighbors.
    let mut free: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    let mut sheets = 0;
    for Blank { id, length, width } in parts {
        if !length.is_finite() || length <= 0.0 || width.is_some_and(|w| !w.is_finite() || w <= 0.0)
        {
            return Err(format!("Invalid blank {id}"));
        }
        if let Some(w) = width {
            let fit = |dx, dy| {
                if length <= dx && w <= dy {
                    Some((length, w, false))
                } else if stock.allow_panel_rotation && w <= dx && length <= dy {
                    Some((w, length, true))
                } else {
                    None
                }
            };
            let (index, (l, h, rotated)) = match free
                .iter()
                .enumerate()
                .find_map(|(i, &(_, _, _, dx, dy))| fit(dx, dy).map(|v| (i, v)))
            {
                Some(v) => v,
                None => {
                    let dims = fit(stock.sheet_length_mm, stock.sheet_width_mm)
                        .ok_or_else(|| format!("Panel {id} exceeds stock"))?;
                    sheets += 1;
                    free.push((
                        sheets,
                        0.0,
                        0.0,
                        stock.sheet_length_mm,
                        stock.sheet_width_mm,
                    ));
                    (free.len() - 1, dims)
                }
            };
            let (sheet, x, y, dx, dy) = free.remove(index);
            if dx > l + kerf {
                free.push((sheet, x + l + kerf, y, dx - l - kerf, dy));
            }
            if dy > h + kerf {
                free.push((sheet, x, y + h + kerf, l, dy - h - kerf));
            }
            placements.push(Placement {
                part_id: id,
                stock_id: format!("sheet-{sheet}"),
                x_mm: x,
                y_mm: y,
                length_mm: l,
                width_mm: Some(h),
                rotated,
            });
        } else {
            if length > stock.rod_length_mm {
                return Err(format!("Rod {id} requires an explicit splice plan"));
            }
            let idx = rods
                .iter()
                .position(|end| end + kerf + length <= stock.rod_length_mm)
                .unwrap_or(rods.len());
            let x = if idx == rods.len() {
                rods.push(length);
                0.0
            } else {
                let start = rods[idx] + kerf;
                rods[idx] = start + length;
                start
            };
            placements.push(Placement {
                part_id: id,
                stock_id: format!("rod-{}", idx + 1),
                x_mm: x,
                y_mm: 0.0,
                length_mm: length,
                width_mm: None,
                rotated: false,
            });
        }
    }
    Ok(Layout{stock,kerf_mm:kerf,method:"first-fit decreasing length, guillotine panels, inter-part kerf only, no optimality or fabrication approval".into(),rods:rods.len(),sheets,placements})
}

pub fn plan(model: &DaskModel, stock: StockSizes, kerf: f64) -> Result<Layout, String> {
    validate_dask_model(model).map_err(|e| e.to_string())?;
    let nodes: BTreeMap<_, _> = model.nodes.iter().map(|n| (&n.id, n.position)).collect();
    let mut blanks = Vec::new();
    let mut section = None;
    let mut thickness = None;
    for p in &model.parts {
        let err = || {
            format!(
                "{} requires explicit homogeneous stock and cut geometry",
                p.id
            )
        };
        let (length, width) = if p.kind == "rod" {
            let s = p.section_id.as_ref().ok_or_else(err)?;
            if section.replace(s).is_some_and(|old| old != s) {
                return Err(err());
            }
            (p.cut_length_mm.ok_or_else(err)?, None)
        } else {
            let t = p.thickness_mm.ok_or_else(err)?;
            if thickness.replace(t).is_some_and(|old| old != t) {
                return Err(err());
            }
            let [a, b, c, d] = p.polygon_node_ids.as_slice() else {
                return Err(err());
            };
            let point = |id: &String| nodes.get(id).copied().ok_or_else(err);
            let (a, b, c, d) = (point(a)?, point(b)?, point(c)?, point(d)?);
            let mut l = 0.0;
            let mut w = 0.0;
            let mut dot: f64 = 0.0;
            for i in 0..3 {
                let u = b[i] - a[i];
                let v = d[i] - a[i];
                // Coordinate closure in mm, then relative orthogonality.
                if (c[i] - a[i] - u - v).abs() > 1e-6 {
                    return Err(err());
                }
                l += u * u;
                w += v * v;
                dot += u * v;
            }
            if dot.abs() > 1e-9 * l.sqrt() * w.sqrt() {
                return Err(err());
            }
            (l.sqrt(), Some(w.sqrt()))
        };
        blanks.push(Blank {
            id: p.id.clone(),
            length,
            width,
        });
    }
    pack(blanks, stock, kerf)
}

#[test]
fn layouts_preserve_grain_and_separation_at_scale() {
    let mut stock = StockSizes {
        rod_length_mm: 1000.0,
        sheet_length_mm: 100.0,
        sheet_width_mm: 50.0,
        allow_panel_rotation: false,
    };
    let blanks = || {
        (0..1024)
            .map(|n| Blank {
                id: n.to_string(),
                length: 10.0,
                width: Some(55.0),
            })
            .collect()
    };
    assert!(pack(blanks(), stock.clone(), 0.5).is_err());
    stock.allow_panel_rotation = true;
    let layout = pack(blanks(), stock, 0.5).unwrap();
    assert_eq!(layout.placements.len(), 1024);
    for (i, a) in layout.placements.iter().enumerate() {
        assert!(a.rotated && a.x_mm + a.length_mm <= 100.0 && a.y_mm + a.width_mm.unwrap() <= 50.0);
        for b in &layout.placements[..i] {
            if a.stock_id == b.stock_id {
                assert!((a.y_mm - b.y_mm).abs() >= 10.5);
            }
        }
    }
}

#[test]
fn kerf_separates_exact_fits_and_disallows_implicit_splices() {
    let stock = StockSizes {
        rod_length_mm: 100.0,
        sheet_length_mm: 200.0,
        sheet_width_mm: 100.0,
        allow_panel_rotation: false,
    };
    let parts = || {
        vec![
            Blank {
                id: "A".into(),
                length: 200.0,
                width: Some(53.0),
            },
            Blank {
                id: "B".into(),
                length: 200.0,
                width: Some(47.0),
            },
            Blank {
                id: "C".into(),
                length: 53.0,
                width: None,
            },
            Blank {
                id: "D".into(),
                length: 47.0,
                width: None,
            },
        ]
    };
    let a = pack(parts(), stock.clone(), 0.0).unwrap();
    assert_eq!((a.rods, a.sheets), (1, 1));
    assert_eq!(a.placements[1].y_mm, 53.0);
    let b = pack(parts(), stock.clone(), 0.5).unwrap();
    assert_eq!((b.rods, b.sheets, b.placements.len()), (2, 2, 4));
    assert!(pack(
        vec![Blank {
            id: "X".into(),
            length: 101.0,
            width: None
        }],
        stock,
        0.5
    )
    .is_err());
}
