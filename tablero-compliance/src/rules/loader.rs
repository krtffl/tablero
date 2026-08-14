use std::collections::HashMap;
use std::path::Path;

use tracing::info;

use crate::error::ComplianceError;
use crate::rules::DecisionTree;

/// Load all YAML decision trees from a directory.
///
/// Scans for `*.yml` and `*.yaml` files, parses each as a
/// [`DecisionTree`], and returns them keyed by tree ID.
///
/// # Errors
///
/// Returns [`ComplianceError::Yaml`] if any file fails to parse.
pub fn load_trees_from_dir(dir: &Path) -> Result<HashMap<String, DecisionTree>, ComplianceError> {
    let mut trees = HashMap::new();

    if !dir.exists() {
        tracing::warn!(path = %dir.display(), "rules directory not found");
        return Ok(trees);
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

        let tree: DecisionTree = serde_yaml_ng::from_str(&content)?;
        info!(tree_id = %tree.id, version = %tree.version, "loaded decision tree");
        trees.insert(tree.id.clone(), tree);
    }

    Ok(trees)
}

/// Load a single decision tree from a YAML string.
///
/// # Errors
///
/// Returns [`ComplianceError::Yaml`] if parsing fails.
pub fn load_tree_from_str(yaml: &str) -> Result<DecisionTree, ComplianceError> {
    let tree: DecisionTree = serde_yaml_ng::from_str(yaml)?;
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn sample_yaml() -> &'static str {
        r#"
id: test_tree
name: "Árbol de prueba"
version: "1.0"
nodes:
  - type: question
    id: q1
    text: "¿Pregunta de prueba?"
    options:
      - label: "Sí"
        next: r_yes
      - label: "No"
        next: r_no
  - type: result
    id: r_yes
    classification: prohibited
    explanation: "Prohibido por prueba."
  - type: result
    id: r_no
    classification: allowed
    explanation: "Permitido."
"#
    }

    #[test]
    fn test_load_tree_from_str() {
        let tree = load_tree_from_str(sample_yaml()).unwrap();
        assert_eq!(tree.id, "test_tree");
        assert_eq!(tree.nodes.len(), 3);
    }

    #[test]
    fn test_load_trees_from_dir() {
        let tmp = TempDir::new().unwrap();
        let file_path = tmp.path().join("test.yml");
        fs::write(&file_path, sample_yaml()).unwrap();

        // Add a non-YAML file that should be ignored
        fs::write(tmp.path().join("readme.txt"), "ignored").unwrap();

        let trees = load_trees_from_dir(tmp.path()).unwrap();
        assert_eq!(trees.len(), 1);
        assert!(trees.contains_key("test_tree"));
    }

    #[test]
    fn test_load_from_nonexistent_dir() {
        let trees = load_trees_from_dir(Path::new("/tmp/nonexistent_compliance_dir")).unwrap();
        assert!(trees.is_empty());
    }

    #[test]
    fn test_node_lookup() {
        let tree = load_tree_from_str(sample_yaml()).unwrap();
        assert!(tree.get_node("q1").is_some());
        assert!(tree.get_node("r_yes").is_some());
        assert!(tree.get_node("nonexistent").is_none());
    }

    #[test]
    fn test_first_node() {
        let tree = load_tree_from_str(sample_yaml()).unwrap();
        let first = tree.first_node().unwrap();
        match first {
            super::super::DecisionNode::Question { id, .. } => assert_eq!(id, "q1"),
            super::super::DecisionNode::Result { .. } => panic!("expected question node"),
        }
    }
}
