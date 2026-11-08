use crate::error::DxfError;
use crate::units::DxfDrawingUnits;
use cemp_geometry::{GeometryModel, GeometryPrimitive};
use dxf::entities::{Arc, Circle, Entity, EntityType, Line, LwPolyline, Polyline, Vertex};
use dxf::{
    Color as DxfColor, Drawing, Handle, LwPolylineVertex, Point as DxfPoint, Vector as DxfVector,
};
use std::io::Write;
use std::path::Path;

/// Options configuring DXF export.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfExportOptions {
    pub units: DxfDrawingUnits,
    pub polyline_encoding: DxfPolylineEncoding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DxfPolylineEncoding {
    Lightweight,
    Legacy2D,
}

impl Default for DxfExportOptions {
    fn default() -> Self {
        Self {
            units: DxfDrawingUnits::Millimeters,
            polyline_encoding: DxfPolylineEncoding::Lightweight,
        }
    }
}

pub struct DxfWriter;

impl DxfWriter {
    fn apply_metadata(dxf_entity: &mut Entity, entity: &cemp_geometry::GeometryEntity) {
        dxf_entity.common.layer = entity.layer().to_string();
        if let Some(h_str) = entity.handle() {
            if let Ok(val) = u64::from_str_radix(h_str, 16) {
                dxf_entity.common.handle = Handle(val);
            } else if let Ok(val) = h_str.parse::<u64>() {
                dxf_entity.common.handle = Handle(val);
            }
        }
        if let Some(c) = entity.metadata.color {
            dxf_entity.common.color = if (0..=255).contains(&c) {
                DxfColor::from_index(c as u8)
            } else {
                DxfColor::by_layer()
            };
        }
    }

    fn add_entity_preserving_handle(drawing: &mut Drawing, entity: Entity, handle: Option<&str>) {
        drawing.add_entity(entity);
        if let Some(handle) = handle {
            let parsed = u64::from_str_radix(handle, 16).or_else(|_| handle.parse::<u64>());
            if let Ok(value) = parsed {
                if let Some(entity) = drawing.entities_mut().last() {
                    entity.common.handle = Handle(value);
                }
            }
        }
    }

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
            if let GeometryPrimitive::Polyline(polyline) = &entity.primitive {
                let mut dxf_entity = match options.polyline_encoding {
                    DxfPolylineEncoding::Lightweight => {
                        let mut poly = LwPolyline::default();
                        poly.set_is_closed(polyline.is_closed());
                        poly.vertices = polyline
                            .vertices()
                            .iter()
                            .map(|vertex| LwPolylineVertex {
                                x: vertex.point().x.value() * scale,
                                y: vertex.point().y.value() * scale,
                                bulge: vertex.bulge_to_next(),
                                ..Default::default()
                            })
                            .collect();
                        Entity::new(EntityType::LwPolyline(poly))
                    }
                    DxfPolylineEncoding::Legacy2D => {
                        let mut poly = Polyline::default();
                        poly.set_is_closed(polyline.is_closed());
                        for vertex in polyline.vertices() {
                            poly.add_vertex(
                                &mut drawing,
                                Vertex {
                                    location: DxfPoint::new(
                                        vertex.point().x.value() * scale,
                                        vertex.point().y.value() * scale,
                                        0.0,
                                    ),
                                    bulge: vertex.bulge_to_next(),
                                    ..Default::default()
                                },
                            );
                        }
                        Entity::new(EntityType::Polyline(poly))
                    }
                };
                Self::apply_metadata(&mut dxf_entity, entity);
                Self::add_entity_preserving_handle(&mut drawing, dxf_entity, entity.handle());
                continue;
            }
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
                GeometryPrimitive::Polyline(_) => unreachable!("handled above"),
            };
            Self::apply_metadata(&mut dxf_entity, entity);
            Self::add_entity_preserving_handle(&mut drawing, dxf_entity, entity.handle());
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
