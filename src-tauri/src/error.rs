use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Falha DXGI: {0}")]
    Dxgi(String),

    #[error("Falha ao ler EDID no Registro do Windows: {0}")]
    Registry(String),

    #[error("EDID inválido ou corrompido: {0}")]
    EdidParse(String),

    #[error("Falha DDC/CI: {0}")]
    Ddc(String),

    #[error("Monitor não encontrado: {0}")]
    DisplayNotFound(String),

    #[error("Erro na construção do perfil ICC/MHC2: {0}")]
    Mhc2Build(String),

    #[error("Falha no Windows Color System (WCS): {0}")]
    Wcs(String),

    #[error("Falha em DisplayConfig / alternância HDR: {0}")]
    DisplayConfig(String),

    #[error("Erro de I/O: {0}")]
    Io(#[from] std::io::Error),

    #[error("Erro de serialização JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
