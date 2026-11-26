//! # 2D Surfaces, Orthotropic Materials & Semi-Rigid Connection Extensions
//!
//! Vendor-neutral extensions to [`StructuralModel`] adding 2D shell/panel
//! elements, thicknesses with explicit openings, orthotropic constitutive
//! properties, line boundary supports, and typed semi-rigid joint springs while
//! preserving 100% backward compatibility with M6.5/M6.6 schemas.

use crate::dynamic::{
    validate_dynamic_definitions, AccelerationTimeHistory, LoadToMassConversion,
    StructuralDampingDefinition, StructuralModalAnalysisSettings, StructuralNodalMass,
    StructuralTimeHistoryAnalysisSettings, StructuralTimeHistoryCase,
};
use crate::verification::InputProvenanceStatus;
use crate::{
    MaterialCategory, StructuralModel, StructuralModelSummary, StructuralNode,
    StructuralValidationError,
};
use cemp_units::{
    AngleRad, DensityKgM3, FiniteFactor, LengthMeter, RotationalStiffnessNmRad, SpecificWeightNM3,
    StressPa, TranslationalStiffnessNM,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Explicit convention defining how primary orthotropic material axis `1` is oriented.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "mode", content = "vector")]
pub enum OrthotropicAxisConvention {
    /// Material axis 1 (e.g., strong grain direction) aligns with local X.
    #[default]
    LocalX,
    /// Material axis 1 aligns with local Y.
    LocalY,
    /// Material axis 1 aligns with the projection of an explicit global unit vector.
    ExplicitVector([f64; 3]),
}

/// Per-property provenance tracking for orthotropic constitutive constants and strengths.
///
/// Prevents a single blanket `Measured` tag from masking unmeasured, assumed, or derived
/// out-of-plane / strength parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OrthotropicPropertyProvenance {
    #[serde(default)]
    pub e1: InputProvenanceStatus,
    #[serde(default)]
    pub e2: InputProvenanceStatus,
    #[serde(default)]
    pub e3: InputProvenanceStatus,
    #[serde(default)]
    pub g12: InputProvenanceStatus,
    #[serde(default)]
    pub g13: InputProvenanceStatus,
    #[serde(default)]
    pub g23: InputProvenanceStatus,
    #[serde(default)]
    pub nu12: InputProvenanceStatus,
    #[serde(default)]
    pub nu13: InputProvenanceStatus,
    #[serde(default)]
    pub nu23: InputProvenanceStatus,
    #[serde(default)]
    pub density: InputProvenanceStatus,
    #[serde(default)]
    pub parallel_strength: InputProvenanceStatus,
    #[serde(default)]
    pub perpendicular_strength: InputProvenanceStatus,
    #[serde(default)]
    pub shear_strength: InputProvenanceStatus,
}

impl Default for OrthotropicPropertyProvenance {
    fn default() -> Self {
        Self::uniform(InputProvenanceStatus::Unknown)
    }
}

impl OrthotropicPropertyProvenance {
    /// Creates a property-level provenance map where every property shares `status`.
    pub fn uniform(status: InputProvenanceStatus) -> Self {
        Self {
            e1: status,
            e2: status,
            e3: status,
            g12: status,
            g13: status,
            g23: status,
            nu12: status,
            nu13: status,
            nu23: status,
            density: status,
            parallel_strength: status,
            perpendicular_strength: status,
            shear_strength: status,
        }
    }

    /// Returns `(field_name, status)` pairs for all 13 tracked orthotropic properties.
    pub fn entries(&self) -> [(&'static str, InputProvenanceStatus); 13] {
        [
            ("e1", self.e1),
            ("e2", self.e2),
            ("e3", self.e3),
            ("g12", self.g12),
            ("g13", self.g13),
            ("g23", self.g23),
            ("nu12", self.nu12),
            ("nu13", self.nu13),
            ("nu23", self.nu23),
            ("density", self.density),
            ("parallel_strength", self.parallel_strength),
            ("perpendicular_strength", self.perpendicular_strength),
            ("shear_strength", self.shear_strength),
        ]
    }

    /// Returns true iff every tracked orthotropic property is [`InputProvenanceStatus::Measured`].
    pub fn all_measured(&self) -> bool {
        self.entries()
            .into_iter()
            .all(|(_, s)| s == InputProvenanceStatus::Measured)
    }

    /// Returns all properties whose provenance is not [`InputProvenanceStatus::Measured`].
    pub fn non_measured_fields(&self) -> Vec<(&'static str, InputProvenanceStatus)> {
        self.entries()
            .into_iter()
            .filter(|(_, s)| *s != InputProvenanceStatus::Measured)
            .collect()
    }

    /// Returns true if any tracked property has [`InputProvenanceStatus::Unknown`] provenance.
    pub fn has_unknown(&self) -> bool {
        self.entries()
            .into_iter()
            .any(|(_, s)| s == InputProvenanceStatus::Unknown)
    }

    /// Returns the most conservative (lowest-confidence) provenance across all 13 properties.
    pub fn worst_status(&self) -> InputProvenanceStatus {
        let rank = |s: InputProvenanceStatus| match s {
            InputProvenanceStatus::Measured => 0,
            InputProvenanceStatus::Estimated => 1,
            InputProvenanceStatus::Assumed => 2,
            InputProvenanceStatus::Unknown => 3,
        };
        self.entries()
            .into_iter()
            .map(|(_, s)| s)
            .max_by_key(|s| rank(*s))
            .unwrap_or(InputProvenanceStatus::Unknown)
    }
}

/// Typed orthotropic constitutive material model (2D plane stress or 3D orthotropy).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralOrthotropicMaterial {
    pub id: u32,
    pub name: String,
    pub category: MaterialCategory,
    /// Young's modulus along primary axis 1 (e.g., grain/fiber direction).
    pub e1: StressPa,
    /// Young's modulus along transverse axis 2.
    pub e2: StressPa,
    /// Out-of-plane Young's modulus along axis 3 (optional for 2D shell formulations).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e3: Option<StressPa>,
    /// In-plane shear modulus G12.
    pub g12: StressPa,
    /// Out-of-plane transverse shear modulus G13.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g13: Option<StressPa>,
    /// Out-of-plane transverse shear modulus G23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g23: Option<StressPa>,
    /// Major in-plane Poisson's ratio ν12.
    pub nu12: FiniteFactor,
    /// Out-of-plane Poisson's ratio ν13.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nu13: Option<FiniteFactor>,
    /// Out-of-plane Poisson's ratio ν23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nu23: Option<FiniteFactor>,
    /// Specific weight γ in N/m³.
    pub unit_weight: SpecificWeightNM3,
    /// Mass density ρ in kg/m³.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<DensityKgM3>,
    /// Axis convention defining principal direction 1.
    #[serde(default)]
    pub fiber_axis_convention: OrthotropicAxisConvention,
    /// Optional design strength parallel to axis 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_strength: Option<StressPa>,
    /// Optional design strength perpendicular to axis 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perpendicular_strength: Option<StressPa>,
    /// Optional in-plane shear strength.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shear_strength: Option<StressPa>,
    /// Explicit provenance status when known at model construction time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<InputProvenanceStatus>,
    /// Per-property provenance map for E1..E3, G12..G23, nu12..nu23, density, and strengths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_provenance: Option<OrthotropicPropertyProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

impl StructuralOrthotropicMaterial {
    /// Validates positivity, finiteness, and thermodynamic positive-definiteness of
    /// the orthotropic elasticity tensor.
    pub fn validate(&self) -> Result<(), StructuralValidationError> {
        let check_pos_stress =
            |val: StressPa, field: &'static str| -> Result<f64, StructuralValidationError> {
                if !val.is_finite() || val.value() <= 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "orthotropic_material",
                        id: self.id,
                        field,
                    });
                }
                Ok(val.value())
            };

        if self.name.trim().is_empty() {
            return Err(StructuralValidationError::EmptyCollection {
                entity: "orthotropic_material",
                id: self.id,
                field: "name",
            });
        }

        let e1 = check_pos_stress(self.e1, "e1")?;
        let e2 = check_pos_stress(self.e2, "e2")?;
        let _g12 = check_pos_stress(self.g12, "g12")?;

        let e3_val = match self.e3 {
            Some(e3) => Some(check_pos_stress(e3, "e3")?),
            None => None,
        };
        if let Some(g13) = self.g13 {
            check_pos_stress(g13, "g13")?;
        }
        if let Some(g23) = self.g23 {
            check_pos_stress(g23, "g23")?;
        }
        if let Some(s) = self.parallel_strength {
            check_pos_stress(s, "parallel_strength")?;
        }
        if let Some(s) = self.perpendicular_strength {
            check_pos_stress(s, "perpendicular_strength")?;
        }
        if let Some(s) = self.shear_strength {
            check_pos_stress(s, "shear_strength")?;
        }

        if !self.unit_weight.is_finite() || self.unit_weight.value() <= 0.0 {
            return Err(StructuralValidationError::NonFiniteValue {
                entity: "orthotropic_material",
                id: self.id,
                field: "unit_weight",
            });
        }
        if let Some(rho) = self.density {
            if !rho.is_finite() || rho.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "orthotropic_material",
                    id: self.id,
                    field: "density",
                });
            }
        }

        let nu12 = self.nu12.value();
        if !nu12.is_finite() {
            return Err(StructuralValidationError::NonFiniteValue {
                entity: "orthotropic_material",
                id: self.id,
                field: "nu12",
            });
        }
        let nu21 = nu12 * (e2 / e1);
        if 1.0 - nu12 * nu21 <= 0.0 {
            return Err(StructuralValidationError::InvalidGeometry {
                entity: "orthotropic_material",
                id: self.id,
                reason: format!(
                    "In-plane Poisson's ratio ν12={} violates positive-definiteness (1 - ν12*ν21 <= 0 with E1={}, E2={})",
                    nu12, e1, e2
                ),
            });
        }

        if let Some(nu13) = self.nu13 {
            if !nu13.value().is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "orthotropic_material",
                    id: self.id,
                    field: "nu13",
                });
            }
            if let Some(e3) = e3_val {
                let nu31 = nu13.value() * (e3 / e1);
                if 1.0 - nu13.value() * nu31 <= 0.0 {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "orthotropic_material",
                        id: self.id,
                        reason: format!(
                            "Out-of-plane Poisson's ratio ν13={} violates positive-definiteness (1 - ν13*ν31 <= 0 with E1={}, E3={})",
                            nu13.value(),
                            e1,
                            e3
                        ),
                    });
                }
            }
        }
        if let Some(nu23) = self.nu23 {
            if !nu23.value().is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "orthotropic_material",
                    id: self.id,
                    field: "nu23",
                });
            }
            if let Some(e3) = e3_val {
                let nu32 = nu23.value() * (e3 / e2);
                if 1.0 - nu23.value() * nu32 <= 0.0 {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "orthotropic_material",
                        id: self.id,
                        reason: format!(
                            "Out-of-plane Poisson's ratio ν23={} violates positive-definiteness (1 - ν23*ν32 <= 0 with E2={}, E3={})",
                            nu23.value(),
                            e2,
                            e3
                        ),
                    });
                }
            }
        }

        if let (Some(e3), Some(nu13), Some(nu23)) = (e3_val, self.nu13, self.nu23) {
            let nu13 = nu13.value();
            let nu23 = nu23.value();
            let nu31 = nu13 * (e3 / e1);
            let nu32 = nu23 * (e3 / e2);
            if 1.0 - nu13 * nu31 <= 0.0 || 1.0 - nu23 * nu32 <= 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "orthotropic_material",
                    id: self.id,
                    reason: "Out-of-plane Poisson ratio exceeds thermodynamic positive-definiteness bound".to_string(),
                });
            }
            let det = 1.0 - nu12 * nu21 - nu23 * nu32 - nu13 * nu31 - 2.0 * nu21 * nu32 * nu13;
            if det <= 0.0 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "orthotropic_material",
                    id: self.id,
                    reason: format!(
                        "3D orthotropic compliance matrix is not positive definite (determinant term = {det:.6e} <= 0)"
                    ),
                });
            }
        }

        if let OrthotropicAxisConvention::ExplicitVector(v) = self.fiber_axis_convention {
            if !v.iter().all(|c| c.is_finite()) {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "orthotropic_material",
                    id: self.id,
                    field: "fiber_axis_convention",
                });
            }
            let norm = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if norm <= 1.0e-9 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "orthotropic_material",
                    id: self.id,
                    reason: "Explicit orthotropic axis vector must be non-zero".to_string(),
                });
            }
        }

        Ok(())
    }
}

/// Unambiguous reference to either an isotropic material in `StructuralModel::materials`
/// or an orthotropic material in `ExtendedStructuralModel::orthotropic_materials`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum MaterialReference {
    Isotropic(u32),
    Orthotropic(u32),
}

/// 2D constant surface thickness and constitutive binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSurfaceThickness {
    pub id: u32,
    pub name: String,
    pub thickness: LengthMeter,
    pub material: MaterialReference,
    /// Rotation angle applied to orthotropic material axes relative to surface local X.
    #[serde(
        default = "crate::typed_serde::zero_angle",
        deserialize_with = "crate::typed_serde::de_quantity_or_f64"
    )]
    pub orthotropic_rotation_rad: AngleRad,
    /// Optional provenance status of the thickness measurement or assumption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<InputProvenanceStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Structural formulation for 2D planar elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceStiffnessType {
    /// Full Kirchhoff/Mindlin shell stiffness (membrane + plate bending).
    Standard,
    /// In-plane membrane stiffness only (zero out-of-plane bending stiffness).
    Membrane,
    /// Out-of-plane bending plate only.
    PlateBending,
    /// Pure tributary load-transfer panel without structural FE stiffness.
    LoadTransfer,
    /// Rigid diaphragm constraint within the surface plane.
    RigidDiaphragm,
    /// Unclassified or solver-specific surface stiffness type.
    Other,
}

/// Vendor-neutral functional role of a 2D surface in a structural building model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StructuralSurfaceClassification {
    WallPanel,
    FloorPlate,
    GussetPlate,
    RoofSlab,
    ShearCore,
    Diaphragm,
    Other,
}

/// Local axis orientation rule for 2D surface element internal forces & orthotropy.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceNormalSense {
    #[default]
    AutoRightHandRule,
    PositiveZ,
    NegativeZ,
    /// Normalized dimensionless spatial normal vector `[nx, ny, nz]`.
    CustomVector([f64; 3]),
}

/// Explicit local axis orientation specification for a 2D surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSurfaceLocalAxes {
    /// Optional dimensionless local X direction vector `[dx, dy, dz]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_x_axis: Option<[f64; 3]>,
    #[serde(
        default = "crate::typed_serde::zero_angle",
        deserialize_with = "crate::typed_serde::de_quantity_or_f64"
    )]
    pub local_rotation_rad: AngleRad,
    #[serde(default)]
    pub normal_sense: SurfaceNormalSense,
}

impl Default for StructuralSurfaceLocalAxes {
    fn default() -> Self {
        Self {
            explicit_x_axis: None,
            local_rotation_rad: AngleRad::new(0.0),
            normal_sense: SurfaceNormalSense::AutoRightHandRule,
        }
    }
}

/// A polygonal cutout/opening inside a 2D structural surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSurfaceOpening {
    pub id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Ordered polygon boundary vertices referencing [`StructuralNode`] IDs.
    pub boundary_node_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

fn default_surface_planarity_tol() -> LengthMeter {
    LengthMeter::new(1.0e-4)
}

/// A 2D planar structural surface element (wall panel, floor diaphragm, or gusset plate).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSurface {
    pub id: u32,
    pub name: String,
    pub surface_type: SurfaceStiffnessType,
    pub classification: StructuralSurfaceClassification,
    pub thickness_id: u32,
    /// Ordered polygon perimeter vertices (>= 3 distinct valid [`StructuralNode`] IDs).
    pub boundary_node_ids: Vec<u32>,
    /// Optional explicit boundary [`StructuralLine`](crate::StructuralLine) IDs forming the loop.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundary_line_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<StructuralSurfaceOpening>,
    #[serde(default)]
    pub local_axes: StructuralSurfaceLocalAxes,
    #[serde(default)]
    pub diaphragm_rigid_in_plane: bool,
    /// Maximum allowed out-of-plane deviation across polygon vertices in meters.
    #[serde(default = "default_surface_planarity_tol")]
    pub planarity_tolerance_m: LengthMeter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

impl StructuralSurface {
    /// Computes the polygon normal unit vector, area (m²), centroid (m), and max
    /// out-of-plane deviation (m) using Newell's method.
    pub fn polygon_metrics(
        node_ids: &[u32],
        node_map: &BTreeMap<u32, &StructuralNode>,
    ) -> Result<([f64; 3], f64, [f64; 3], f64), String> {
        if node_ids.len() < 3 {
            return Err("Polygon requires at least 3 boundary nodes".to_string());
        }
        let mut pts = Vec::with_capacity(node_ids.len());
        let mut seen = BTreeSet::new();
        for &nid in node_ids {
            if !seen.insert(nid) {
                return Err(format!("Duplicate boundary node {nid} in polygon loop"));
            }
            let node = node_map
                .get(&nid)
                .ok_or_else(|| format!("Missing node {nid}"))?;
            pts.push([node.x.value(), node.y.value(), node.z.value()]);
        }

        let mut nx = 0.0;
        let mut ny = 0.0;
        let mut nz = 0.0;
        let mut cx = 0.0;
        let mut cy = 0.0;
        let mut cz = 0.0;
        let n = pts.len();
        for i in 0..n {
            let p = pts[i];
            let q = pts[(i + 1) % n];
            nx += (p[1] - q[1]) * (p[2] + q[2]);
            ny += (p[2] - q[2]) * (p[0] + q[0]);
            nz += (p[0] - q[0]) * (p[1] + q[1]);
            cx += p[0];
            cy += p[1];
            cz += p[2];
        }
        let inv_n = 1.0 / (n as f64);
        let centroid = [cx * inv_n, cy * inv_n, cz * inv_n];
        let norm_len = (nx * nx + ny * ny + nz * nz).sqrt();
        let area = 0.5 * norm_len;
        if area <= 1.0e-10 {
            return Err(format!(
                "Degenerate/collinear polygon has near-zero area ({area:.3e} m²)"
            ));
        }
        let unit_normal = [nx / norm_len, ny / norm_len, nz / norm_len];
        let mut max_dev = 0.0_f64;
        for p in &pts {
            let dev = ((p[0] - centroid[0]) * unit_normal[0]
                + (p[1] - centroid[1]) * unit_normal[1]
                + (p[2] - centroid[2]) * unit_normal[2])
                .abs();
            if dev > max_dev {
                max_dev = dev;
            }
        }
        Ok((unit_normal, area, centroid, max_dev))
    }
}

/// Dimension-safe translational DOF restraint or elastic spring in SI `N/m`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "type", content = "stiffness")]
pub enum TranslationalDofBehavior {
    Fixed,
    Free,
    Spring(TranslationalStiffnessNM),
}

impl<'de> Deserialize<'de> for TranslationalDofBehavior {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case", tag = "type", content = "stiffness")]
        enum Raw {
            Fixed,
            Free,
            Spring(
                #[serde(deserialize_with = "crate::typed_serde::de_quantity_or_f64")]
                TranslationalStiffnessNM,
            ),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Fixed => Ok(Self::Fixed),
            Raw::Free => Ok(Self::Free),
            Raw::Spring(k) => Ok(Self::Spring(k)),
        }
    }
}

/// Dimension-safe rotational DOF restraint or elastic spring in SI `N·m/rad`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "type", content = "stiffness")]
pub enum RotationalDofBehavior {
    Fixed,
    Free,
    Spring(RotationalStiffnessNmRad),
}

impl<'de> Deserialize<'de> for RotationalDofBehavior {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case", tag = "type", content = "stiffness")]
        enum Raw {
            Fixed,
            Free,
            Spring(
                #[serde(deserialize_with = "crate::typed_serde::de_quantity_or_f64")]
                RotationalStiffnessNmRad,
            ),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Fixed => Ok(Self::Fixed),
            Raw::Free => Ok(Self::Free),
            Raw::Spring(k) => Ok(Self::Spring(k)),
        }
    }
}

/// Coordinate orientation for line boundary supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineSupportCoordinateSystem {
    Global,
    LocalLine,
}

/// Continuous support boundary along 1D edges or 2D surface boundary lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLineSupport {
    pub id: u32,
    pub name: String,
    pub line_ids: Vec<u32>,
    pub translation_x: TranslationalDofBehavior,
    pub translation_y: TranslationalDofBehavior,
    pub translation_z: TranslationalDofBehavior,
    pub rotation_x: RotationalDofBehavior,
    pub rotation_y: RotationalDofBehavior,
    pub rotation_z: RotationalDofBehavior,
    pub coordinate_system: LineSupportCoordinateSystem,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Constitutive behavior of a structural connection joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionModelKind {
    Rigid,
    Pinned,
    SemiRigid,
    NonlinearSpring,
}

/// Explicit joint / connection stiffness record linking members and/or surfaces at a node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralSemiRigidJoint {
    pub id: u32,
    pub name: String,
    pub node_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connected_member_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connected_surface_ids: Vec<u32>,
    pub connection_kind: ConnectionModelKind,
    pub translation_x: TranslationalDofBehavior,
    pub translation_y: TranslationalDofBehavior,
    pub translation_z: TranslationalDofBehavior,
    pub rotation_x: RotationalDofBehavior,
    pub rotation_y: RotationalDofBehavior,
    pub rotation_z: RotationalDofBehavior,
    pub provenance: InputProvenanceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Explicit tower/group-scoped rigid or semi-rigid diaphragm constraint.
/// Prevents blindly merging disconnected towers sharing the same Z elevation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralDiaphragmGroup {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower: Option<String>,
    #[serde(default = "default_diaphragm_axis")]
    pub axis: String,
    pub node_ids: Vec<u32>,
    #[serde(default)]
    pub semi_rigid: bool,
}

fn default_diaphragm_axis() -> String {
    "Z".to_string()
}

/// Linear 2-joint (or grounded) link property definition (`PropLink.SetLinear`) in SI units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLinearLinkProperty {
    pub id: u32,
    pub name: String,
    pub dof_active: [bool; 6],
    pub dof_fixed: [bool; 6],
    /// Effective linear stiffness in SI (`N/m` for indices 0..3, `N*m/rad` for indices 3..6).
    pub stiffness_si: [f64; 6],
    /// Effective damping in SI (`N*s/m` for indices 0..3, `N*m*s/rad` for indices 3..6).
    #[serde(default)]
    pub damping_si: [f64; 6],
    #[serde(default)]
    pub dj2_m: f64,
    #[serde(default)]
    pub dj3_m: f64,
    #[serde(default)]
    pub ke_coupled: bool,
    #[serde(default)]
    pub ce_coupled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Explicit 2-node structural link element (`LinkObj`) referencing a [`StructuralLinearLinkProperty`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuralLinkElement {
    pub id: u32,
    pub name: String,
    pub node_i: u32,
    pub node_j: u32,
    pub property_id: u32,
    #[serde(default)]
    pub local_axis_angle_deg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Summary statistics for an [`ExtendedStructuralModel`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExtendedStructuralModelSummary {
    pub base: StructuralModelSummary,
    pub orthotropic_material_count: usize,
    pub surface_thickness_count: usize,
    pub surface_count: usize,
    pub surface_opening_count: usize,
    pub line_support_count: usize,
    pub semi_rigid_joint_count: usize,
    pub nodal_mass_count: usize,
    pub load_to_mass_count: usize,
    pub damping_definition_count: usize,
    pub modal_analysis_setting_count: usize,
    pub accelerogram_count: usize,
    pub time_history_setting_count: usize,
    pub time_history_case_count: usize,
    #[serde(default)]
    pub surface_load_count: usize,
    #[serde(default)]
    pub line_load_count: usize,
    #[serde(default)]
    pub temperature_load_count: usize,
    #[serde(default)]
    pub stability_analysis_setting_count: usize,
    #[serde(default)]
    pub response_spectrum_count: usize,
    #[serde(default)]
    pub spectral_analysis_setting_count: usize,
    #[serde(default)]
    pub diaphragm_group_count: usize,
    #[serde(default)]
    pub link_count: usize,
}

/// Backward-compatible extended structural model schema supporting 1D members,
/// 2D surfaces/openings, orthotropic materials, line supports, semi-rigid joints,
/// and dynamic modal/time-history definitions.
///
/// Uses `#[serde(flatten)]` on `base` with `skip_serializing_if = "Vec::is_empty"` on
/// extension vectors so models with only 1D static components serialize byte-for-byte
/// identically to [`StructuralModel`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExtendedStructuralModel {
    #[serde(flatten)]
    pub base: StructuralModel,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orthotropic_materials: Vec<StructuralOrthotropicMaterial>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_thicknesses: Vec<StructuralSurfaceThickness>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<StructuralSurface>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_supports: Vec<StructuralLineSupport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub semi_rigid_joints: Vec<StructuralSemiRigidJoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodal_masses: Vec<StructuralNodalMass>,
    /// Nodal masses already include structural element mass and replace automatic element inertia.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nodal_mass_includes_elements: bool,
    /// Disjoint groups of nodes that move as a rigid body with their original offsets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rigid_body_node_groups: Vec<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_to_mass_conversions: Vec<LoadToMassConversion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub damping_definitions: Vec<StructuralDampingDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modal_analysis_settings: Vec<StructuralModalAnalysisSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accelerograms: Vec<AccelerationTimeHistory>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_history_analysis_settings: Vec<StructuralTimeHistoryAnalysisSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_history_cases: Vec<StructuralTimeHistoryCase>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_loads: Vec<crate::extended_loads::StructuralSurfaceLoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_loads: Vec<crate::extended_loads::StructuralLineLoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temperature_loads: Vec<crate::extended_loads::StructuralTemperatureLoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stability_analysis_settings:
        Vec<crate::extended_loads::StructuralStabilityAnalysisSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub response_spectra: Vec<crate::extended_loads::StructuralResponseSpectrum>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectral_analysis_settings: Vec<crate::extended_loads::StructuralSpectralAnalysisSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diaphragm_groups: Vec<StructuralDiaphragmGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link_properties: Vec<StructuralLinearLinkProperty>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<StructuralLinkElement>,
}

impl From<StructuralModel> for ExtendedStructuralModel {
    fn from(base: StructuralModel) -> Self {
        Self::from_base(base)
    }
}

impl ExtendedStructuralModel {
    /// Wraps an existing M6.5/M6.6 [`StructuralModel`] cleanly with empty extensions.
    pub fn from_base(base: StructuralModel) -> Self {
        Self {
            base,
            orthotropic_materials: Vec::new(),
            surface_thicknesses: Vec::new(),
            surfaces: Vec::new(),
            line_supports: Vec::new(),
            semi_rigid_joints: Vec::new(),
            nodal_masses: Vec::new(),
            nodal_mass_includes_elements: false,
            rigid_body_node_groups: Vec::new(),
            load_to_mass_conversions: Vec::new(),
            damping_definitions: Vec::new(),
            modal_analysis_settings: Vec::new(),
            accelerograms: Vec::new(),
            time_history_analysis_settings: Vec::new(),
            time_history_cases: Vec::new(),
            surface_loads: Vec::new(),
            line_loads: Vec::new(),
            temperature_loads: Vec::new(),
            stability_analysis_settings: Vec::new(),
            response_spectra: Vec::new(),
            spectral_analysis_settings: Vec::new(),
            diaphragm_groups: Vec::new(),
            link_properties: Vec::new(),
            links: Vec::new(),
        }
    }

    /// Computes summary statistics across base and extended structural entities.
    pub fn summary(&self) -> ExtendedStructuralModelSummary {
        let opening_count = self.surfaces.iter().map(|s| s.openings.len()).sum();
        ExtendedStructuralModelSummary {
            base: self.base.summary(),
            orthotropic_material_count: self.orthotropic_materials.len(),
            surface_thickness_count: self.surface_thicknesses.len(),
            surface_count: self.surfaces.len(),
            surface_opening_count: opening_count,
            line_support_count: self.line_supports.len(),
            semi_rigid_joint_count: self.semi_rigid_joints.len(),
            nodal_mass_count: self.nodal_masses.len(),
            load_to_mass_count: self.load_to_mass_conversions.len(),
            damping_definition_count: self.damping_definitions.len(),
            modal_analysis_setting_count: self.modal_analysis_settings.len(),
            accelerogram_count: self.accelerograms.len(),
            time_history_setting_count: self.time_history_analysis_settings.len(),
            time_history_case_count: self.time_history_cases.len(),
            surface_load_count: self.surface_loads.len(),
            line_load_count: self.line_loads.len(),
            temperature_load_count: self.temperature_loads.len(),
            stability_analysis_setting_count: self.stability_analysis_settings.len(),
            response_spectrum_count: self.response_spectra.len(),
            spectral_analysis_setting_count: self.spectral_analysis_settings.len(),
            diaphragm_group_count: self.diaphragm_groups.len(),
            link_count: self.links.len(),
        }
    }

    /// Returns true if no M6.7+ 2D, orthotropic, semi-rigid, or dynamic extensions are populated.
    pub fn is_pure_base_1d(&self) -> bool {
        self.orthotropic_materials.is_empty()
            && self.surface_thicknesses.is_empty()
            && self.surfaces.is_empty()
            && self.line_supports.is_empty()
            && self.semi_rigid_joints.is_empty()
            && self.nodal_masses.is_empty()
            && self.load_to_mass_conversions.is_empty()
            && self.damping_definitions.is_empty()
            && self.modal_analysis_settings.is_empty()
            && self.accelerograms.is_empty()
            && self.time_history_analysis_settings.is_empty()
            && self.time_history_cases.is_empty()
            && self.surface_loads.is_empty()
            && self.line_loads.is_empty()
            && self.temperature_loads.is_empty()
            && self.stability_analysis_settings.is_empty()
            && self.response_spectra.is_empty()
            && self.spectral_analysis_settings.is_empty()
            && self.diaphragm_groups.is_empty()
            && self.link_properties.is_empty()
            && self.links.is_empty()
    }

    /// Deterministic canonical SHA-256 digest of the complete extended model.
    pub fn canonical_sha256(&self) -> Result<String, String> {
        if self.is_pure_base_1d() {
            return self.base.canonical_sha256();
        }
        // Normalize once through a JSON round-trip so `#[serde(flatten)]` / float
        // representation yields identical bytes before and after disk persistence.
        let initial_bytes = serde_json::to_vec(self).map_err(|e| {
            format!("Failed to serialize ExtendedStructuralModel for canonical hash: {e}")
        })?;
        let normalized: Self = serde_json::from_slice(&initial_bytes).map_err(|e| {
            format!("Failed to normalize ExtendedStructuralModel for canonical hash: {e}")
        })?;
        let bytes = serde_json::to_vec(&normalized).map_err(|e| {
            format!("Failed to re-serialize ExtendedStructuralModel for canonical hash: {e}")
        })?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }

    /// Validates both base 1D model integrity and all extended 2D, orthotropic, and
    /// semi-rigid connection definitions without silent coercion.
    pub fn validate(&self) -> Result<(), StructuralValidationError> {
        self.base.validate()?;

        let node_map: BTreeMap<u32, &StructuralNode> =
            self.base.nodes.iter().map(|n| (n.id, n)).collect();
        let line_map: BTreeMap<u32, &crate::StructuralLine> =
            self.base.lines.iter().map(|l| (l.id, l)).collect();
        let member_map: BTreeMap<u32, &crate::StructuralMember> =
            self.base.members.iter().map(|m| (m.id, m)).collect();
        let line_set: BTreeSet<u32> = line_map.keys().copied().collect();
        let iso_mat_set: BTreeSet<u32> = self.base.materials.iter().map(|m| m.id).collect();

        let mut constrained_nodes = BTreeSet::new();
        for group in &self.rigid_body_node_groups {
            if group.len() < 2
                || group
                    .iter()
                    .any(|node| !node_map.contains_key(node) || !constrained_nodes.insert(*node))
            {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "rigid_body_node_group",
                    id: group.first().copied().unwrap_or_default(),
                    reason: "Each group requires at least two existing nodes, each used once across all groups".into(),
                });
            }
        }

        // 1. Orthotropic materials
        let mut ortho_mat_set = BTreeSet::new();
        for mat in &self.orthotropic_materials {
            if !ortho_mat_set.insert(mat.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "orthotropic_material",
                    id: mat.id,
                });
            }
            mat.validate()?;
        }

        // 2. Surface thicknesses
        let mut thickness_set = BTreeSet::new();
        for thick in &self.surface_thicknesses {
            if !thickness_set.insert(thick.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "surface_thickness",
                    id: thick.id,
                });
            }
            if thick.name.trim().is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "surface_thickness",
                    id: thick.id,
                    field: "name",
                });
            }
            if !thick.thickness.is_finite() || thick.thickness.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "surface_thickness",
                    id: thick.id,
                    field: "thickness",
                });
            }
            if !thick.orthotropic_rotation_rad.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "surface_thickness",
                    id: thick.id,
                    field: "orthotropic_rotation_rad",
                });
            }
            match thick.material {
                MaterialReference::Isotropic(mid) => {
                    if !iso_mat_set.contains(&mid) {
                        return Err(StructuralValidationError::MissingReference {
                            entity: "surface_thickness",
                            id: thick.id,
                            target: "material",
                            target_id: mid,
                        });
                    }
                }
                MaterialReference::Orthotropic(oid) => {
                    if !ortho_mat_set.contains(&oid) {
                        return Err(StructuralValidationError::MissingReference {
                            entity: "surface_thickness",
                            id: thick.id,
                            target: "orthotropic_material",
                            target_id: oid,
                        });
                    }
                }
            }
        }

        // 3. 2D Surfaces & openings
        let mut surface_set = BTreeSet::new();
        let mut opening_set = BTreeSet::new();
        for surf in &self.surfaces {
            if !surface_set.insert(surf.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "surface",
                    id: surf.id,
                });
            }
            if surf.name.trim().is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "surface",
                    id: surf.id,
                    field: "name",
                });
            }
            if !thickness_set.contains(&surf.thickness_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "surface",
                    id: surf.id,
                    target: "surface_thickness",
                    target_id: surf.thickness_id,
                });
            }
            if !surf.planarity_tolerance_m.is_finite() || surf.planarity_tolerance_m.value() <= 0.0
            {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "surface",
                    id: surf.id,
                    field: "planarity_tolerance_m",
                });
            }
            if !surf.local_axes.local_rotation_rad.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "surface",
                    id: surf.id,
                    field: "local_rotation_rad",
                });
            }
            if let Some(x_vec) = surf.local_axes.explicit_x_axis {
                if !x_vec.iter().all(|c| c.is_finite())
                    || (x_vec[0] * x_vec[0] + x_vec[1] * x_vec[1] + x_vec[2] * x_vec[2]).sqrt()
                        <= 1.0e-9
                {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "surface",
                        id: surf.id,
                        reason: "explicit_x_axis must be finite and non-zero".to_string(),
                    });
                }
            }
            if let SurfaceNormalSense::CustomVector(n_vec) = surf.local_axes.normal_sense {
                if !n_vec.iter().all(|c| c.is_finite())
                    || (n_vec[0] * n_vec[0] + n_vec[1] * n_vec[1] + n_vec[2] * n_vec[2]).sqrt()
                        <= 1.0e-9
                {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "surface",
                        id: surf.id,
                        reason: "Custom normal vector must be finite and non-zero".to_string(),
                    });
                }
            }

            if surf.boundary_node_ids.len() < 3 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "surface",
                    id: surf.id,
                    reason: format!(
                        "Surface requires at least 3 boundary nodes, found {}",
                        surf.boundary_node_ids.len()
                    ),
                });
            }
            for &nid in &surf.boundary_node_ids {
                if !node_map.contains_key(&nid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "surface",
                        id: surf.id,
                        target: "node",
                        target_id: nid,
                    });
                }
            }
            for &lid in &surf.boundary_line_ids {
                if !line_set.contains(&lid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "surface",
                        id: surf.id,
                        target: "line",
                        target_id: lid,
                    });
                }
            }

            let (surf_normal, surf_area, surf_centroid, max_dev) =
                StructuralSurface::polygon_metrics(&surf.boundary_node_ids, &node_map).map_err(
                    |reason| StructuralValidationError::InvalidGeometry {
                        entity: "surface",
                        id: surf.id,
                        reason,
                    },
                )?;

            if max_dev > surf.planarity_tolerance_m.value() {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "surface",
                    id: surf.id,
                    reason: format!(
                        "Surface vertices deviate from best-fit plane by {:.3e} m (tolerance {:.3e} m)",
                        max_dev,
                        surf.planarity_tolerance_m.value()
                    ),
                });
            }

            for opening in &surf.openings {
                if !opening_set.insert(opening.id) {
                    return Err(StructuralValidationError::DuplicateId {
                        entity: "surface_opening",
                        id: opening.id,
                    });
                }
                for &nid in &opening.boundary_node_ids {
                    if !node_map.contains_key(&nid) {
                        return Err(StructuralValidationError::MissingReference {
                            entity: "surface_opening",
                            id: opening.id,
                            target: "node",
                            target_id: nid,
                        });
                    }
                }
                let (_op_normal, op_area, op_centroid, op_dev) =
                    StructuralSurface::polygon_metrics(&opening.boundary_node_ids, &node_map)
                        .map_err(|reason| StructuralValidationError::InvalidGeometry {
                            entity: "surface_opening",
                            id: opening.id,
                            reason,
                        })?;
                if op_dev > surf.planarity_tolerance_m.value() {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "surface_opening",
                        id: opening.id,
                        reason: format!("Opening vertices deviate from plane by {:.3e} m", op_dev),
                    });
                }
                let offset_from_parent = ((op_centroid[0] - surf_centroid[0]) * surf_normal[0]
                    + (op_centroid[1] - surf_centroid[1]) * surf_normal[1]
                    + (op_centroid[2] - surf_centroid[2]) * surf_normal[2])
                    .abs();
                if offset_from_parent > surf.planarity_tolerance_m.value() {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "surface_opening",
                        id: opening.id,
                        reason: format!(
                            "Opening centroid is out of parent surface {} plane by {:.3e} m",
                            surf.id, offset_from_parent
                        ),
                    });
                }
                if op_area >= surf_area {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "surface_opening",
                        id: opening.id,
                        reason: format!(
                            "Opening area ({op_area:.6} m²) must be strictly smaller than parent surface area ({surf_area:.6} m²)"
                        ),
                    });
                }
            }
        }

        // 4. Line supports
        let mut line_sup_set = BTreeSet::new();
        for ls in &self.line_supports {
            if !line_sup_set.insert(ls.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "line_support",
                    id: ls.id,
                });
            }
            if ls.name.trim().is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "line_support",
                    id: ls.id,
                    field: "name",
                });
            }
            if ls.line_ids.is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "line_support",
                    id: ls.id,
                    field: "line_ids",
                });
            }
            for &lid in &ls.line_ids {
                if !line_set.contains(&lid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "line_support",
                        id: ls.id,
                        target: "line",
                        target_id: lid,
                    });
                }
            }
            validate_dof_set(
                "line_support",
                ls.id,
                [ls.translation_x, ls.translation_y, ls.translation_z],
                [ls.rotation_x, ls.rotation_y, ls.rotation_z],
            )?;
        }

        // 5. Semi-rigid joints
        let mut joint_set = BTreeSet::new();
        for joint in &self.semi_rigid_joints {
            if !joint_set.insert(joint.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "semi_rigid_joint",
                    id: joint.id,
                });
            }
            if joint.name.trim().is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "semi_rigid_joint",
                    id: joint.id,
                    field: "name",
                });
            }
            if !node_map.contains_key(&joint.node_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "semi_rigid_joint",
                    id: joint.id,
                    target: "node",
                    target_id: joint.node_id,
                });
            }
            if joint.connected_member_ids.is_empty() && joint.connected_surface_ids.is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "semi_rigid_joint",
                    id: joint.id,
                    field: "connected_member_ids",
                });
            }
            for &mid in &joint.connected_member_ids {
                let Some(member) = member_map.get(&mid) else {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "semi_rigid_joint",
                        id: joint.id,
                        target: "member",
                        target_id: mid,
                    });
                };
                if let Some(line) = line_map.get(&member.line_id) {
                    if !line.node_ids.contains(&joint.node_id) {
                        return Err(StructuralValidationError::InvalidGeometry {
                            entity: "semi_rigid_joint",
                            id: joint.id,
                            reason: format!(
                                "Joint node {} does not lie on connected member {mid}",
                                joint.node_id
                            ),
                        });
                    }
                }
            }
            for &sid in &joint.connected_surface_ids {
                let Some(surf) = self.surfaces.iter().find(|s| s.id == sid) else {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "semi_rigid_joint",
                        id: joint.id,
                        target: "surface",
                        target_id: sid,
                    });
                };
                if !surf.boundary_node_ids.contains(&joint.node_id) {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "semi_rigid_joint",
                        id: joint.id,
                        reason: format!(
                            "Joint node {} does not lie on boundary of connected surface {sid}",
                            joint.node_id
                        ),
                    });
                }
            }
            validate_dof_set(
                "semi_rigid_joint",
                joint.id,
                [
                    joint.translation_x,
                    joint.translation_y,
                    joint.translation_z,
                ],
                [joint.rotation_x, joint.rotation_y, joint.rotation_z],
            )?;
        }

        validate_dynamic_definitions(
            &self.base.nodes,
            &self.base.load_cases,
            &self.nodal_masses,
            &self.load_to_mass_conversions,
            &self.damping_definitions,
            &self.modal_analysis_settings,
            &self.accelerograms,
            &self.time_history_analysis_settings,
            &self.time_history_cases,
        )?;

        let modal_set: BTreeSet<u32> = self.modal_analysis_settings.iter().map(|m| m.id).collect();
        crate::extended_loads::validate_extended_loads_and_analyses(
            &self.base.load_cases,
            &line_set,
            &self.base.members,
            &surface_set,
            &modal_set,
            &self.surface_loads,
            &self.line_loads,
            &self.temperature_loads,
            &self.stability_analysis_settings,
            &self.response_spectra,
            &self.spectral_analysis_settings,
        )?;

        // 6. Tower/group-scoped diaphragm constraints
        let mut diaph_names = BTreeSet::new();
        let mut diaph_nodes = BTreeSet::new();
        for (idx, dg) in self.diaphragm_groups.iter().enumerate() {
            let gid = (idx + 1) as u32;
            let trimmed = dg.name.trim();
            if trimmed.is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "diaphragm_group",
                    id: gid,
                    field: "name",
                });
            }
            if !diaph_names.insert(trimmed.to_string()) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "diaphragm_group",
                    id: gid,
                });
            }
            if !matches!(dg.axis.as_str(), "X" | "Y" | "Z") {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "diaphragm_group",
                    id: gid,
                    reason: format!("Invalid diaphragm axis '{}'; expected X, Y, or Z", dg.axis),
                });
            }
            if dg.node_ids.len() < 2 {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "diaphragm_group",
                    id: gid,
                    reason: "Diaphragm group requires at least 2 nodes".to_string(),
                });
            }
            let mut local_seen = BTreeSet::new();
            for &nid in &dg.node_ids {
                if !node_map.contains_key(&nid) {
                    return Err(StructuralValidationError::MissingReference {
                        entity: "diaphragm_group",
                        id: gid,
                        target: "node",
                        target_id: nid,
                    });
                }
                if !local_seen.insert(nid) {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "diaphragm_group",
                        id: gid,
                        reason: format!("Duplicate node {nid} in diaphragm group '{}'", dg.name),
                    });
                }
                if !diaph_nodes.insert(nid) {
                    return Err(StructuralValidationError::InvalidGeometry {
                        entity: "diaphragm_group",
                        id: gid,
                        reason: format!(
                            "Node {nid} belongs to multiple diaphragm groups; twin-tower diaphragms must remain disjoint"
                        ),
                    });
                }
            }
        }

        // 7. Linear link properties & 2-node links
        let mut link_prop_set = BTreeSet::new();
        for lp in &self.link_properties {
            if !link_prop_set.insert(lp.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "link_property",
                    id: lp.id,
                });
            }
            if lp.name.trim().is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "link_property",
                    id: lp.id,
                    field: "name",
                });
            }
            if !lp.dj2_m.is_finite() || !lp.dj3_m.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "link_property",
                    id: lp.id,
                    field: "dj2_m/dj3_m",
                });
            }
            for k in lp.stiffness_si {
                if !k.is_finite() || k < 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "link_property",
                        id: lp.id,
                        field: "stiffness_si",
                    });
                }
            }
            for c in lp.damping_si {
                if !c.is_finite() || c < 0.0 {
                    return Err(StructuralValidationError::NonFiniteValue {
                        entity: "link_property",
                        id: lp.id,
                        field: "damping_si",
                    });
                }
            }
        }

        let mut link_set = BTreeSet::new();
        for lk in &self.links {
            if !link_set.insert(lk.id) {
                return Err(StructuralValidationError::DuplicateId {
                    entity: "link",
                    id: lk.id,
                });
            }
            if lk.name.trim().is_empty() {
                return Err(StructuralValidationError::EmptyCollection {
                    entity: "link",
                    id: lk.id,
                    field: "name",
                });
            }
            if lk.node_i == lk.node_j {
                return Err(StructuralValidationError::InvalidGeometry {
                    entity: "link",
                    id: lk.id,
                    reason: format!(
                        "2-node link '{}' cannot connect node {} to itself",
                        lk.name, lk.node_i
                    ),
                });
            }
            if !node_map.contains_key(&lk.node_i) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "link",
                    id: lk.id,
                    target: "node",
                    target_id: lk.node_i,
                });
            }
            if !node_map.contains_key(&lk.node_j) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "link",
                    id: lk.id,
                    target: "node",
                    target_id: lk.node_j,
                });
            }
            if !link_prop_set.contains(&lk.property_id) {
                return Err(StructuralValidationError::MissingReference {
                    entity: "link",
                    id: lk.id,
                    target: "link_property",
                    target_id: lk.property_id,
                });
            }
            if !lk.local_axis_angle_deg.is_finite() {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity: "link",
                    id: lk.id,
                    field: "local_axis_angle_deg",
                });
            }
        }

        Ok(())
    }
}

pub(crate) fn validate_dof_set(
    entity: &'static str,
    id: u32,
    trans: [TranslationalDofBehavior; 3],
    rot: [RotationalDofBehavior; 3],
) -> Result<(), StructuralValidationError> {
    let trans_fields = ["translation_x", "translation_y", "translation_z"];
    for (idx, dof) in trans.iter().enumerate() {
        if let TranslationalDofBehavior::Spring(k) = dof {
            if !k.is_finite() || k.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity,
                    id,
                    field: trans_fields[idx],
                });
            }
        }
    }
    let rot_fields = ["rotation_x", "rotation_y", "rotation_z"];
    for (idx, dof) in rot.iter().enumerate() {
        if let RotationalDofBehavior::Spring(k) = dof {
            if !k.is_finite() || k.value() <= 0.0 {
                return Err(StructuralValidationError::NonFiniteValue {
                    entity,
                    id,
                    field: rot_fields[idx],
                });
            }
        }
    }
    Ok(())
}
