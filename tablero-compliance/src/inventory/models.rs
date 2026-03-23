use serde::{Deserialize, Serialize};

/// An AI system registered in the compliance inventory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiSystem {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    pub provider: Option<String>,
    pub purpose: String,
    pub department: Option<String>,
    pub risk_classification: Option<String>,
    pub status: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl AiSystem {
    /// Human-readable risk classification label in Spanish.
    #[must_use]
    pub fn risk_label(&self) -> &str {
        match self.risk_classification.as_deref() {
            Some("prohibited") => "Prohibido",
            Some("high_risk") => "Alto riesgo",
            Some("limited_risk") => "Riesgo limitado",
            Some("minimal_risk") => "Riesgo mínimo",
            Some("not_prohibited") => "No prohibido",
            Some("not_high_risk") => "No alto riesgo",
            Some(other) => other,
            None => "Sin clasificar",
        }
    }

    /// CSS class for the risk badge.
    #[must_use]
    pub fn risk_css_class(&self) -> &str {
        match self.risk_classification.as_deref() {
            Some("prohibited") => "badge-danger",
            Some("high_risk") => "badge-warning",
            Some("limited_risk") => "badge-info",
            Some("minimal_risk") => "badge-success",
            _ => "badge-neutral",
        }
    }

    /// Human-readable status label in Spanish.
    #[must_use]
    pub fn status_label(&self) -> &str {
        match self.status.as_str() {
            "draft" => "Borrador",
            "classified" => "Clasificado",
            "in_compliance" => "En cumplimiento",
            "retired" => "Retirado",
            _ => &self.status,
        }
    }
}
