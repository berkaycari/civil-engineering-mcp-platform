use crate::error::DxfError;
use crate::units::DxfDrawingUnits;
use cemp_geometry::{GeometryModel, GeometryPrimitive};
use dxf::entities::{Arc, Circle, Entity, EntityType, Line};
use dxf::{Color as DxfColor, Drawing, Handle, Point as DxfPoint, Vector as DxfVector};
use std::io::Write;
use std::path::Path;

/// Options configuring DXF export.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfExportOptions {
    pub units: DxfDrawingUnits,
}

impl Default for DxfExportOptions {
    fn default() -> Self {
        Self {
            units: DxfDrawingUnits::Millimeters,
        }
    }
}

pub struct DxfWriter;

impl DxfWriter {
    /// Generates a `dxf::Drawing` from a `GeometryModel` using the specified export options.
    pub fn build_drawing(
        model: &GeometryModel,
        options: &DxfExportOptions,
    ) -> Result<Drawing, DxfError> {
        let mut drawing = Drawing::new();
        // Set DXF version to R2000 or newer so that $INSUNITS (introduced in R2000) is serialized
        drawing.header.version = dxf::enums::AcadVersion::R2000;
        drawing.header.default_drawing_units = options.units.to_dxf_units()?;

        let m_factor = options.units.to_meters_factor()?;
        let scale = 1.0 / m_factor;

        for entity in model.entities() {
            let mut dxf_entity = match &entity.primitive {
                GeometryPrimitive::Line(line) => {
                    let p1 = DxfPoint::new(
                        line.start.x.value() * scale,
                        line.start.y.value() * scale,
                        0.0,
                    );
                    let p2 =
                        DxfPoint::new(line.end.x.value() * scale, line.end.y.value() * scale, 0.0);
                    let dxf_line = Line {
                        p1,
                        p2,
                        thickness: 0.0,
                        extrusion_direction: DxfVector::new(0.0, 0.0, 1.0),
                    };
                    Entity::new(EntityType::Line(dxf_line))
                }
                GeometryPrimitive::Circle(circle) => {
                    let center = DxfPoint::new(
                        circle.center.x.value() * scale,
                        circle.center.y.value() * scale,
                        0.0,
                    );
                    let radius = circle.radius.value() * scale;
                    let dxf_circle = Circle {
                        center,
                        radius,
                        thickness: 0.0,
                        normal: DxfVector::new(0.0, 0.0, 1.0),
                    };
                    Entity::new(EntityType::Circle(dxf_circle))
                }
                GeometryPrimitive::Arc(arc) => {
                    let center = DxfPoint::new(
                        arc.center.x.value() * scale,
                        arc.center.y.value() * scale,
                        0.0,
                    );
                    let radius = arc.radius.value() * scale;
                    let dxf_arc = Arc {
                        center,
                        radius,
                        start_angle: arc.start_angle_deg(),
                        end_angle: arc.end_angle_deg(),
                        thickness: 0.0,
                        normal: DxfVector::new(0.0, 0.0, 1.0),
                    };
                    Entity::new(EntityType::Arc(dxf_arc))
                }
            };

            dxf_entity.common.layer = entity.layer().to_string();

            if let Some(h_str) = entity.handle() {
                if let Ok(val) = u64::from_str_radix(h_str, 16) {
                    dxf_entity.common.handle = Handle(val);
                } else if let Ok(val) = h_str.parse::<u64>() {
                    dxf_entity.common.handle = Handle(val);
                }
            }

            if let Some(c) = entity.metadata.color {
                if (0..=255).contains(&c) {
                    dxf_entity.common.color = DxfColor::from_index(c as u8);
                } else {
                    dxf_entity.common.color = DxfColor::by_layer();
                }
            }

            drawing.add_entity(dxf_entity);
        }

        Ok(drawing)
    }

    /// Serializes a CEMP `GeometryModel` into a DXF file on disk.
    pub fn write_to_file(
        model: &GeometryModel,
        path: impl AsRef<Path>,
        options: &DxfExportOptions,
    ) -> Result<(), DxfError> {
        let drawing = Self::build_drawing(model, options)?;
        drawing.save_file(path)?;
        Ok(())
    }

    /// Serializes a CEMP `GeometryModel` to any `std::io::Write` sink.
    pub fn write_to_writer<W: Write>(
        model: &GeometryModel,
        writer: &mut W,
        options: &DxfExportOptions,
    ) -> Result<(), DxfError> {
        let drawing = Self::build_drawing(model, options)?;
        drawing.save(writer)?;
        Ok(())
    }
}
