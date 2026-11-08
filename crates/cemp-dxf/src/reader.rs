use crate::error::{DxfError, UnsupportedEntityWarning};
use crate::units::DxfDrawingUnits;
use cemp_geometry::{
    Arc2, Circle2, EntityMetadata, GeometricTolerance, GeometryEntity, GeometryModel, LineSegment2,
    Point2,
};
use cemp_units::LengthMeter;
use dxf::entities::EntityType;
use dxf::Drawing;
use std::io::Read;
use std::path::Path;

/// Import policy for handling unsupported DXF entities or non-planar geometries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportPolicy {
    /// In strict mode, unsupported entities or non-planar geometry fail the entire import.
    #[default]
    Strict,
    /// In permissive mode, unsupported entities are skipped and collected as warnings.
    Permissive,
}

/// Options configuring the DXF reader and unit interpretation.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfImportOptions {
    pub policy: ImportPolicy,
    pub unit_override: Option<DxfDrawingUnits>,
    pub tolerance: GeometricTolerance,
}

impl Default for DxfImportOptions {
    fn default() -> Self {
        Self {
            policy: ImportPolicy::Strict,
            unit_override: None,
            tolerance: GeometricTolerance::default(),
        }
    }
}

/// Result of a successful DXF import containing the normalized model and diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportResult {
    pub model: GeometryModel,
    pub units: DxfDrawingUnits,
    pub warnings: Vec<UnsupportedEntityWarning>,
}

pub struct DxfReader;

impl DxfReader {
    /// Reads a DXF drawing from any `std::io::Read` stream and converts supported entities.
    pub fn read_from_reader<R: Read>(
        reader: &mut R,
        options: &DxfImportOptions,
    ) -> Result<ImportResult, DxfError> {
        let drawing = Drawing::load(reader)?;
        Self::convert_drawing(drawing, options)
    }

    /// Reads a DXF drawing from a file path.
    pub fn read_from_file(
        path: impl AsRef<Path>,
        options: &DxfImportOptions,
    ) -> Result<ImportResult, DxfError> {
        let drawing = Drawing::load_file(path)?;
        Self::convert_drawing(drawing, options)
    }

    fn convert_drawing(
        drawing: Drawing,
        options: &DxfImportOptions,
    ) -> Result<ImportResult, DxfError> {
        // Resolve drawing units
        let raw_dxf_units = drawing.header.default_drawing_units;
        let detected_units = DxfDrawingUnits::from_dxf_units(raw_dxf_units)?;

        let effective_units = match (detected_units, options.unit_override) {
            (DxfDrawingUnits::Unitless, Some(override_unit)) => override_unit,
            (DxfDrawingUnits::Unitless, None) => {
                return Err(DxfError::UnitlessDrawingWithoutOverride);
            }
            (units, Some(override_unit)) => {
                if units != override_unit {
                    // Caller explicitly overrides drawing units
                    override_unit
                } else {
                    units
                }
            }
            (units, None) => units,
        };

        let scale = effective_units.to_meters_factor()?;
        let mut model = GeometryModel::new();
        let mut warnings = Vec::new();
        let tol = &options.tolerance;

        for e in drawing.entities() {
            let layer = if e.common.layer.is_empty() {
                "0".to_string()
            } else {
                e.common.layer.clone()
            };

            let handle = if e.common.handle.0 != 0 {
                Some(format!("{:X}", e.common.handle.0))
            } else {
                None
            };

            let color = if e.common.color.is_by_layer() {
                None
            } else {
                e.common.color.index().map(|idx| idx as i16)
            };

            let metadata = EntityMetadata {
                layer: layer.clone(),
                handle: handle.clone(),
                color,
            };

            match &e.specific {
                EntityType::Line(line) => {
                    // Check planar XY coordinates
                    if !tol.approx_eq(line.p1.z, 0.0) || !tol.approx_eq(line.p2.z, 0.0) {
                        let warn = UnsupportedEntityWarning {
                            entity_type: "LINE".to_string(),
                            layer: layer.clone(),
                            handle: handle.clone(),
                            reason: format!(
                                "Non-planar LINE with non-zero Z coordinate (p1.z={}, p2.z={})",
                                line.p1.z, line.p2.z
                            ),
                        };
                        if options.policy == ImportPolicy::Strict {
                            return Err(DxfError::UnsupportedEntity {
                                entity_type: warn.entity_type,
                                layer: warn.layer,
                                handle: warn.handle,
                                reason: warn.reason,
                            });
                        } else {
                            warnings.push(warn);
                            continue;
                        }
                    }

                    // Check extrusion direction (standard planar XY modelspace extrusion is (0, 0, 1))
                    let ext = &line.extrusion_direction;
                    if !tol.approx_eq(ext.x, 0.0)
                        || !tol.approx_eq(ext.y, 0.0)
                        || !tol.approx_eq(ext.z, 1.0)
                    {
                        let warn = UnsupportedEntityWarning {
                            entity_type: "LINE".to_string(),
                            layer: layer.clone(),
                            handle: handle.clone(),
                            reason: format!(
                                "LINE with non-standard extrusion direction ({}, {}, {})",
                                ext.x, ext.y, ext.z
                            ),
                        };
                        if options.policy == ImportPolicy::Strict {
                            return Err(DxfError::UnsupportedEntity {
                                entity_type: warn.entity_type,
                                layer: warn.layer,
                                handle: warn.handle,
                                reason: warn.reason,
                            });
                        } else {
                            warnings.push(warn);
                            continue;
                        }
                    }

                    let p1_res = Point2::from_xy_meters(line.p1.x * scale, line.p1.y * scale);
                    let p2_res = Point2::from_xy_meters(line.p2.x * scale, line.p2.y * scale);

                    let (p1, p2) = match (p1_res, p2_res) {
                        (Ok(p1), Ok(p2)) => (p1, p2),
                        (Err(err), _) | (_, Err(err)) => {
                            if options.policy == ImportPolicy::Strict {
                                return Err(DxfError::GeometryError(err));
                            } else {
                                warnings.push(UnsupportedEntityWarning {
                                    entity_type: "LINE".to_string(),
                                    layer,
                                    handle,
                                    reason: err.to_string(),
                                });
                                continue;
                            }
                        }
                    };

                    match LineSegment2::new_with_tolerance(p1, p2, tol) {
                        Ok(segment) => {
                            let mut entity = GeometryEntity::line(segment);
                            entity.metadata = metadata;
                            model.add_entity(entity);
                        }
                        Err(err) => {
                            if options.policy == ImportPolicy::Strict {
                                return Err(DxfError::GeometryError(err));
                            } else {
                                warnings.push(UnsupportedEntityWarning {
                                    entity_type: "LINE".to_string(),
                                    layer,
                                    handle,
                                    reason: err.to_string(),
                                });
                            }
                        }
                    }
                }
                EntityType::Circle(circle) => {
                    // Check planar Z
                    if !tol.approx_eq(circle.center.z, 0.0) {
                        let warn = UnsupportedEntityWarning {
                            entity_type: "CIRCLE".to_string(),
                            layer: layer.clone(),
                            handle: handle.clone(),
                            reason: format!(
                                "Non-planar CIRCLE with non-zero Z coordinate ({})",
                                circle.center.z
                            ),
                        };
                        if options.policy == ImportPolicy::Strict {
                            return Err(DxfError::UnsupportedEntity {
                                entity_type: warn.entity_type,
                                layer: warn.layer,
                                handle: warn.handle,
                                reason: warn.reason,
                            });
                        } else {
                            warnings.push(warn);
                            continue;
                        }
                    }

                    // Check normal vector
                    let norm = &circle.normal;
                    if !tol.approx_eq(norm.x, 0.0)
                        || !tol.approx_eq(norm.y, 0.0)
                        || !tol.approx_eq(norm.z, 1.0)
                    {
                        let warn = UnsupportedEntityWarning {
                            entity_type: "CIRCLE".to_string(),
                            layer: layer.clone(),
                            handle: handle.clone(),
                            reason: format!(
                                "CIRCLE with non-standard normal vector ({}, {}, {})",
                                norm.x, norm.y, norm.z
                            ),
                        };
                        if options.policy == ImportPolicy::Strict {
                            return Err(DxfError::UnsupportedEntity {
                                entity_type: warn.entity_type,
                                layer: warn.layer,
                                handle: warn.handle,
                                reason: warn.reason,
                            });
                        } else {
                            warnings.push(warn);
                            continue;
                        }
                    }

                    let center_res =
                        Point2::from_xy_meters(circle.center.x * scale, circle.center.y * scale);
                    let center = match center_res {
                        Ok(c) => c,
                        Err(err) => {
                            if options.policy == ImportPolicy::Strict {
                                return Err(DxfError::GeometryError(err));
                            } else {
                                warnings.push(UnsupportedEntityWarning {
                                    entity_type: "CIRCLE".to_string(),
                                    layer,
                                    handle,
                                    reason: err.to_string(),
                                });
                                continue;
                            }
                        }
                    };

                    let radius = LengthMeter::new(circle.radius * scale);
                    match Circle2::new_with_tolerance(center, radius, tol) {
                        Ok(c) => {
                            let mut entity = GeometryEntity::circle(c);
                            entity.metadata = metadata;
                            model.add_entity(entity);
                        }
                        Err(err) => {
                            if options.policy == ImportPolicy::Strict {
                                return Err(DxfError::GeometryError(err));
                            } else {
                                warnings.push(UnsupportedEntityWarning {
                                    entity_type: "CIRCLE".to_string(),
                                    layer,
                                    handle,
                                    reason: err.to_string(),
                                });
                            }
                        }
                    }
                }
                EntityType::Arc(arc) => {
                    // Check planar Z
                    if !tol.approx_eq(arc.center.z, 0.0) {
                        let warn = UnsupportedEntityWarning {
                            entity_type: "ARC".to_string(),
                            layer: layer.clone(),
                            handle: handle.clone(),
                            reason: format!(
                                "Non-planar ARC with non-zero Z coordinate ({})",
                                arc.center.z
                            ),
                        };
                        if options.policy == ImportPolicy::Strict {
                            return Err(DxfError::UnsupportedEntity {
                                entity_type: warn.entity_type,
                                layer: warn.layer,
                                handle: warn.handle,
                                reason: warn.reason,
                            });
                        } else {
                            warnings.push(warn);
                            continue;
                        }
                    }

                    // Check normal vector
                    let norm = &arc.normal;
                    if !tol.approx_eq(norm.x, 0.0)
                        || !tol.approx_eq(norm.y, 0.0)
                        || !tol.approx_eq(norm.z, 1.0)
                    {
                        let warn = UnsupportedEntityWarning {
                            entity_type: "ARC".to_string(),
                            layer: layer.clone(),
                            handle: handle.clone(),
                            reason: format!(
                                "ARC with non-standard normal vector ({}, {}, {})",
                                norm.x, norm.y, norm.z
                            ),
                        };
                        if options.policy == ImportPolicy::Strict {
                            return Err(DxfError::UnsupportedEntity {
                                entity_type: warn.entity_type,
                                layer: warn.layer,
                                handle: warn.handle,
                                reason: warn.reason,
                            });
                        } else {
                            warnings.push(warn);
                            continue;
                        }
                    }

                    let center_res =
                        Point2::from_xy_meters(arc.center.x * scale, arc.center.y * scale);
                    let center = match center_res {
                        Ok(c) => c,
                        Err(err) => {
                            if options.policy == ImportPolicy::Strict {
                                return Err(DxfError::GeometryError(err));
                            } else {
                                warnings.push(UnsupportedEntityWarning {
                                    entity_type: "ARC".to_string(),
                                    layer,
                                    handle,
                                    reason: err.to_string(),
                                });
                                continue;
                            }
                        }
                    };

                    let radius = LengthMeter::new(arc.radius * scale);
                    match Arc2::new_with_tolerance(
                        center,
                        radius,
                        arc.start_angle.to_radians(),
                        arc.end_angle.to_radians(),
                        tol,
                    ) {
                        Ok(a) => {
                            let mut entity = GeometryEntity::arc(a);
                            entity.metadata = metadata;
                            model.add_entity(entity);
                        }
                        Err(err) => {
                            if options.policy == ImportPolicy::Strict {
                                return Err(DxfError::GeometryError(err));
                            } else {
                                warnings.push(UnsupportedEntityWarning {
                                    entity_type: "ARC".to_string(),
                                    layer,
                                    handle,
                                    reason: err.to_string(),
                                });
                            }
                        }
                    }
                }
                other => {
                    let type_name = format!("{other:?}");
                    let warn = UnsupportedEntityWarning {
                        entity_type: type_name,
                        layer,
                        handle,
                        reason: "Entity type is not in the initial M2.1 planar CAD subset (LINE, CIRCLE, ARC)"
                            .to_string(),
                    };
                    if options.policy == ImportPolicy::Strict {
                        return Err(DxfError::UnsupportedEntity {
                            entity_type: warn.entity_type,
                            layer: warn.layer,
                            handle: warn.handle,
                            reason: warn.reason,
                        });
                    } else {
                        warnings.push(warn);
                    }
                }
            }
        }

        Ok(ImportResult {
            model,
            units: effective_units,
            warnings,
        })
    }
}
