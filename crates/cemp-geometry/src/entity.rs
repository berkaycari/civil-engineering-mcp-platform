use crate::arc::Arc2;
use crate::bbox::BoundingBox2;
use crate::circle::Circle2;
use crate::line::LineSegment2;
use crate::polyline::Polyline2;
use serde::{Deserialize, Serialize};

/// Geometric primitive enumeration for CEMP 2D CAD domain model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GeometryPrimitive {
    Line(LineSegment2),
    Circle(Circle2),
    Arc(Arc2),
    Polyline(Polyline2),
}

impl GeometryPrimitive {
    /// Computes the axis-aligned bounding box of the geometric primitive.
    pub fn bounding_box(&self) -> BoundingBox2 {
        match self {
            GeometryPrimitive::Line(l) => l.bounding_box(),
            GeometryPrimitive::Circle(c) => c.bounding_box(),
            GeometryPrimitive::Arc(a) => a.bounding_box(),
            GeometryPrimitive::Polyline(p) => p.bounding_box(),
        }
    }

    /// Returns human-readable entity type name.
    pub fn type_name(&self) -> &'static str {
        match self {
            GeometryPrimitive::Line(_) => "LINE",
            GeometryPrimitive::Circle(_) => "CIRCLE",
            GeometryPrimitive::Arc(_) => "ARC",
            GeometryPrimitive::Polyline(_) => "LWPOLYLINE",
        }
    }

    pub fn length(&self) -> Option<cemp_units::LengthMeter> {
        match self {
            Self::Line(line) => Some(line.length()),
            Self::Arc(arc) => Some(arc.length()),
            Self::Polyline(polyline) => Some(polyline.length()),
            Self::Circle(_) => None,
        }
    }
}

/// Metadata associated with a geometric entity (layer, source handle, color, source entity type).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityMetadata {
    pub layer: String,
    pub handle: Option<String>,
    pub color: Option<i16>,
    #[serde(default)]
    pub source_type: Option<String>,
}

impl Default for EntityMetadata {
    fn default() -> Self {
        Self {
            layer: "0".to_string(),
            handle: None,
            color: None,
            source_type: None,
        }
    }
}

impl EntityMetadata {
    pub fn new(layer: impl Into<String>) -> Self {
        Self {
            layer: layer.into(),
            handle: None,
            color: None,
            source_type: None,
        }
    }

    pub fn with_source_type(mut self, source_type: impl Into<String>) -> Self {
        self.source_type = Some(source_type.into());
        self
    }

    pub fn source_type(&self) -> Option<&str> {
        self.source_type.as_deref()
    }
}

/// A CEMP geometry entity coupling a geometric primitive with engineering metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryEntity {
    pub primitive: GeometryPrimitive,
    pub metadata: EntityMetadata,
}

impl GeometryEntity {
    pub fn new(primitive: GeometryPrimitive, metadata: EntityMetadata) -> Self {
        Self {
            primitive,
            metadata,
        }
    }

    /// Convenience constructor for a line entity with default metadata.
    pub fn line(line: LineSegment2) -> Self {
        Self {
            primitive: GeometryPrimitive::Line(line),
            metadata: EntityMetadata::default(),
        }
    }

    /// Convenience constructor for a circle entity with default metadata.
    pub fn circle(circle: Circle2) -> Self {
        Self {
            primitive: GeometryPrimitive::Circle(circle),
            metadata: EntityMetadata::default(),
        }
    }

    /// Convenience constructor for an arc entity with default metadata.
    pub fn arc(arc: Arc2) -> Self {
        Self {
            primitive: GeometryPrimitive::Arc(arc),
            metadata: EntityMetadata::default(),
        }
    }

    pub fn polyline(polyline: Polyline2) -> Self {
        Self {
            primitive: GeometryPrimitive::Polyline(polyline),
            metadata: EntityMetadata::default(),
        }
    }

    /// Sets the layer name.
    pub fn with_layer(mut self, layer: impl Into<String>) -> Self {
        self.metadata.layer = layer.into();
        self
    }

    /// Sets the source entity handle.
    pub fn with_handle(mut self, handle: impl Into<String>) -> Self {
        self.metadata.handle = Some(handle.into());
        self
    }

    /// Sets the entity color.
    pub fn with_color(mut self, color: i16) -> Self {
        self.metadata.color = Some(color);
        self
    }

    /// Returns the layer name of the entity.
    pub fn layer(&self) -> &str {
        &self.metadata.layer
    }

    /// Returns the optional handle of the entity.
    pub fn handle(&self) -> Option<&str> {
        self.metadata.handle.as_deref()
    }

    /// Sets the original source entity type (e.g. "LWPOLYLINE", "POLYLINE", "LINE", "CIRCLE", "ARC").
    pub fn with_source_type(mut self, source_type: impl Into<String>) -> Self {
        self.metadata.source_type = Some(source_type.into());
        self
    }

    /// Returns the optional original source entity type.
    pub fn source_type(&self) -> Option<&str> {
        self.metadata.source_type()
    }

    /// Computes the bounding box of the entity's geometry.
    pub fn bounding_box(&self) -> BoundingBox2 {
        self.primitive.bounding_box()
    }
}

/// In-memory CEMP geometry model representing a collection of entities.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GeometryModel {
    entities: Vec<GeometryEntity>,
}

impl GeometryModel {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
        }
    }

    /// Adds an entity to the model.
    pub fn add_entity(&mut self, entity: GeometryEntity) {
        self.entities.push(entity);
    }

    /// Returns a slice of the entities in the model.
    pub fn entities(&self) -> &[GeometryEntity] {
        &self.entities
    }

    /// Returns a mutable reference to entities in the model.
    pub fn entities_mut(&mut self) -> &mut Vec<GeometryEntity> {
        &mut self.entities
    }

    /// Consumes the model and returns the vector of entities.
    pub fn into_entities(self) -> Vec<GeometryEntity> {
        self.entities
    }

    /// Number of entities in the model.
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Checks if the model contains zero entities.
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Computes the composite bounding box enclosing all entities in the model.
    pub fn bounding_box(&self) -> Option<BoundingBox2> {
        let mut iter = self.entities.iter();
        let first = iter.next()?.bounding_box();
        let mut bbox = first;
        for entity in iter {
            bbox = bbox.union(&entity.bounding_box());
        }
        Some(bbox)
    }

    /// Filters entities belonging to the specified layer.
    pub fn filter_by_layer(&self, layer: &str) -> Vec<&GeometryEntity> {
        self.entities
            .iter()
            .filter(|e| e.layer() == layer)
            .collect()
    }

    /// Returns a deduplicated, sorted list of all layer names present in the model.
    pub fn layers(&self) -> Vec<String> {
        let mut layers: Vec<String> = self
            .entities
            .iter()
            .map(|e| e.layer().to_string())
            .collect();
        layers.sort();
        layers.dedup();
        layers
    }
}
