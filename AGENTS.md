# Regras de Arquitetura - LumaSync HDR

## Diretrizes Gerais
- NUNCA use dados simulados (mocks) ou placeholders nas chamadas Win32, DXGI, EDID ou WCS.
- Todo código `unsafe` em Rust (chamadas FFI para `windows` crate) deve ser encapsulado em funções seguras que retornam `Result<T, AppError>` via `thiserror`.
- Sempre libere handles do Windows (`CloseHandle`, `DestroyPhysicalMonitors`, `RegCloseKey`) usando RAII (`Drop`).

## Regras para Perfis ICC v4 e Tag MHC2
- Todos os valores inteiros e de ponto fixo no arquivo `.icm` DEVEM ser gravados em **Big-Endian** (`byteorder::BigEndian`).
- Todas as tags ICC devem ter alinhamento (padding) múltiplo de 4 bytes.
- Valores de luminância e matriz na tag `MHC2` utilizam o formato `s15Fixed16Number` (`(valor * 65536.0).round() as i32`).
- O perfil gerado deve incluir obrigatoriamente a tag `chad` (Chromatic Adaptation Matrix - Bradford) para evitar rejeição pelo Windows Color System (WCS).

## Fluxo de Desenvolvimento
- Construa e teste um módulo por vez via `cargo test` antes de avançar para a UI.
