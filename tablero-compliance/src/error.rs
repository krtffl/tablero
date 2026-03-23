use thiserror::Error;

/// Result alias for compliance operations.
pub type Result<T> = std::result::Result<T, ComplianceError>;

/// Domain errors for the EU AI Act compliance module.
#[derive(Error, Debug)]
pub enum ComplianceError {
    #[error("sistema IA no encontrado: {0}")]
    SystemNotFound(i64),

    #[error("evaluación en curso ya existe para el sistema {0}")]
    AssessmentInProgress(i64),

    #[error("regla no encontrada: {0}")]
    RuleNotFound(String),

    #[error("guía no encontrada: {0}")]
    GuideNotFound(String),

    #[error("datos inválidos: {0}")]
    InvalidInput(String),

    #[error("error de base de datos: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("error YAML: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    #[error("error interno: {0}")]
    Internal(String),
}
