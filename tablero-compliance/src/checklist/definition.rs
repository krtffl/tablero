use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::ComplianceError;

/// A checklist guide definition loaded from YAML.
///
/// Checklists represent AESIA (Agencia Española de Supervisión de la IA)
/// compliance guides or internal compliance requirements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistDefinition {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub sections: Vec<ChecklistSection>,
}

/// A section within a checklist.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistSection {
    pub id: String,
    pub title: String,
    pub items: Vec<ChecklistItem>,
}

/// A single checklist item (question/requirement).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: String,
    pub text: String,
    pub input_type: String, // "yes_no", "text", "scale"
    pub required: bool,
}

impl ChecklistDefinition {
    /// Count total items across all sections.
    #[must_use]
    pub fn total_items(&self) -> usize {
        self.sections.iter().map(|s| s.items.len()).sum()
    }

    /// Count required items across all sections.
    #[must_use]
    pub fn required_items(&self) -> usize {
        self.sections
            .iter()
            .flat_map(|s| &s.items)
            .filter(|i| i.required)
            .count()
    }

    /// Collect all item IDs for quick lookup.
    #[must_use]
    pub fn all_item_ids(&self) -> Vec<&str> {
        self.sections
            .iter()
            .flat_map(|s| &s.items)
            .map(|i| i.id.as_str())
            .collect()
    }

    /// Collect all required item IDs.
    #[must_use]
    pub fn required_item_ids(&self) -> Vec<&str> {
        self.sections
            .iter()
            .flat_map(|s| &s.items)
            .filter(|i| i.required)
            .map(|i| i.id.as_str())
            .collect()
    }
}

/// Load all checklist definitions from a directory of YAML files.
///
/// # Errors
///
/// Returns [`ComplianceError::Yaml`] if any file fails to parse.
pub fn load_checklists_from_dir(
    dir: &Path,
) -> Result<HashMap<String, ChecklistDefinition>, ComplianceError> {
    let mut checklists = HashMap::new();

    if !dir.exists() {
        tracing::warn!(path = %dir.display(), "checklists directory not found");
        return Ok(checklists);
    }

    let entries = std::fs::read_dir(dir).map_err(|e| {
        ComplianceError::Internal(format!(
            "no se puede leer directorio {}: {e}",
            dir.display()
        ))
    })?;

    for entry in entries {
        let entry = entry.map_err(|e| ComplianceError::Internal(e.to_string()))?;
        let path = entry.path();

        let is_yaml = path
            .extension()
            .is_some_and(|ext| ext == "yml" || ext == "yaml");

        if !is_yaml {
            continue;
        }

        let content = std::fs::read_to_string(&path).map_err(|e| {
            ComplianceError::Internal(format!("no se puede leer {}: {e}", path.display()))
        })?;

        let checklist: ChecklistDefinition = serde_yaml_ng::from_str(&content)?;
        tracing::info!(checklist_id = %checklist.id, "loaded checklist definition");
        checklists.insert(checklist.id.clone(), checklist);
    }

    Ok(checklists)
}

/// Load a single checklist from a YAML string.
///
/// # Errors
///
/// Returns [`ComplianceError::Yaml`] if parsing fails.
pub fn load_checklist_from_str(yaml: &str) -> Result<ChecklistDefinition, ComplianceError> {
    let checklist: ChecklistDefinition = serde_yaml_ng::from_str(yaml)?;
    Ok(checklist)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_checklist_yaml() -> &'static str {
        r#"
id: test_guide
name: "Guía de prueba"
description: "Descripción de prueba"
sections:
  - id: sec1
    title: "Sección 1"
    items:
      - id: s1_i1
        text: "¿Requisito obligatorio?"
        input_type: "yes_no"
        required: true
      - id: s1_i2
        text: "Comentario opcional"
        input_type: "text"
        required: false
  - id: sec2
    title: "Sección 2"
    items:
      - id: s2_i1
        text: "¿Otro requisito?"
        input_type: "yes_no"
        required: true
"#
    }

    #[test]
    fn test_load_checklist_from_str() {
        let cl = load_checklist_from_str(sample_checklist_yaml()).unwrap();
        assert_eq!(cl.id, "test_guide");
        assert_eq!(cl.sections.len(), 2);
        assert_eq!(cl.total_items(), 3);
        assert_eq!(cl.required_items(), 2);
    }

    #[test]
    fn test_all_item_ids() {
        let cl = load_checklist_from_str(sample_checklist_yaml()).unwrap();
        let ids = cl.all_item_ids();
        assert_eq!(ids, vec!["s1_i1", "s1_i2", "s2_i1"]);
    }

    #[test]
    fn test_required_item_ids() {
        let cl = load_checklist_from_str(sample_checklist_yaml()).unwrap();
        let ids = cl.required_item_ids();
        assert_eq!(ids, vec!["s1_i1", "s2_i1"]);
    }
}
