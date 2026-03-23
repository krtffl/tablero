pub mod classifier;
pub mod loader;

use serde::Deserialize;

/// A decision tree for EU AI Act risk classification.
///
/// Each tree represents a section of the regulation (e.g., Article 5
/// prohibited practices, Article 6 high-risk classification).
#[derive(Debug, Clone, Deserialize)]
pub struct DecisionTree {
    pub id: String,
    pub name: String,
    pub version: String,
    pub nodes: Vec<DecisionNode>,
}

/// A node in the decision tree — either a question or a terminal result.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub enum DecisionNode {
    #[serde(rename = "question")]
    Question {
        id: String,
        text: String,
        help: Option<String>,
        options: Vec<DecisionOption>,
    },
    #[serde(rename = "result")]
    Result {
        id: String,
        classification: String,
        explanation: String,
    },
}

/// An answer option within a question node, pointing to the next node.
#[derive(Debug, Clone, Deserialize)]
pub struct DecisionOption {
    pub label: String,
    pub next: String,
}

impl DecisionTree {
    /// Find a node by its ID.
    #[must_use]
    pub fn get_node(&self, node_id: &str) -> Option<&DecisionNode> {
        self.nodes.iter().find(|n| match n {
            DecisionNode::Question { id, .. } | DecisionNode::Result { id, .. } => id == node_id,
        })
    }

    /// Get the first node in the tree (the entry point).
    #[must_use]
    pub fn first_node(&self) -> Option<&DecisionNode> {
        self.nodes.first()
    }
}
