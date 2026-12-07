# LumaSync HDR

Aplicativo desktop nativo para **Windows 11** construído com **Tauri v2 (Rust + React/TypeScript/Tailwind CSS)** focado em calibração automática de HDR baseada na telemetria real de hardware do monitor, geração de perfis **ICC v4 com tag proprietária Microsoft `MHC2`** e validação visual em **Direct3D 11 / DXGI HDR10 nativo**.

---

## O Problema que o LumaSync HDR Resolve

No Windows 11, o pipeline de *Advanced Color* (HDR) depende dos metadados estáticos anunciados pelo monitor via EDID (`CTA-861`) e de perfis de calibração de hardware (`MHC2`). Na prática, a maioria dos monitores apresenta problemas recorrentes:

- **Divergência de luminância no EDID**: diversos monitores reportam picos incorretos (ex.: `465 nits` em painéis QD-OLED de `1000 nits`, ou `1499 nits` em monitores DisplayHDR 400/600), causando **clipping prematuro de altas luzes** ou desperdício de alcance dinâmico.
- ***Black crush* e cinzas lavados**: a curva *piecewise* sRGB usada pelo compositor do Windows 11 ao mapear conteúdo SDR em modo HDR eleva os tons próximos ao preto, enquanto pisos de preto mal configurados (`0.0 nits` em painéis IPS/VA) esmagam detalhes em sombras.
- **Desvios de saturação em BT.2020**: painéis com cobertura parcial de DCI-P3 (ex.: 88% DCI-P3) sofrem lavagem de cor ou *clipping* cromático quando recebem ganho de saturação exagerado sem compensação proporcional ao gamut real.
- **Limitação de ferramentas web/SDR para teste visual**: janelas HTML/WebView2 padrão limitam a renderização ao brilho SDR do desktop (`80 nits` / `1.0`), impedindo validar o verdadeiro ponto de *clipping* em `400–1000+ nits`.

O **LumaSync HDR** automatiza toda a cadeia — da leitura direta do hardware até a instalação imediata no *Windows Color System (WCS)* e verificação em janela DXGI HDR10 10-bit real — sem depender de mocks, drivers de terceiros ou edição manual no `colorcpl`.

---

## Funcionalidades Principais

- **Telemetria Real `DXGI 1.6` + `EDID CTA-861`**:
  - Consulta direta via `CreateDXGIFactory1` → `IDXGIAdapter1` → `IDXGIOutput6::GetDesc1()` + `EnumDisplaySettingsW` + `QueryDisplayConfig`, expondo resolução, taxa de atualização, profundidade de cor (`bits_per_color`, com alerta automático se o HDR estiver rodando em `8-bit`), espaço de cor, luminâncias (`MinLuminance`, `MaxLuminance`, `MaxFullFrameLuminance`), nível de branco SDR e primárias CIE 1931 reais.
  - Leitura do blob bruto EDID diretamente no Registro do Windows (`HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY\...\Device Parameters\EDID`), extraindo Manufacturer ID, Product Code, Monitor Name (tag `0xFC`), Colorimetry (`0x05`) e **HDR Static Metadata Data Block (`0x06`)**.
- **Banco de Painéis Calibrados (`panels.json`) & Solver Proporcional**:
  - Catálogo local embutido no binário e nos recursos do instalador com medições reais para famílias Samsung Odyssey (VA/IPS/QD-OLED), LG UltraGear (Nano IPS/WOLED), ASUS ROG Swift, Alienware QD-OLED, MSI, Gigabyte e Sony INZONE, além de heurística automática baseada nas primárias CIE 1931 + CTA-861 para monitores não listados.
  - Cálculo automático de ganho cromático proporcional à cobertura **DCI-P3** real do painel (ex.: teto de `+14%` para 88% DCI-P3), preservando o eixo neutro.
- **Compilador Binário `ICC v4` + Tag `MHC2` (Big-Endian)**:
  - Gera perfis `.icm` compatíveis com ICC v4.3 em **Big-Endian** (`byteorder::BigEndian`), com alinhamento rigoroso de 4 bytes em todas as 13 tags obrigatórias (`desc`, `cprt`, `wtpt`, `bkpt`, `rXYZ`, `gXYZ`, `bXYZ`, `rTRC`, `gTRC`, `bTRC`, `chad` Bradford D50, `lumi`) e a tag privada **`MHC2`** da Microsoft em `s15Fixed16Number`.
  - Inclui metadados ST.2086 (`min_nits` / `max_nits`), matriz 3×4 de saturação BT.2020 com soma unitária por linha e **1D LUT 1024 pontos** com correção opcional sRGB → Gamma 2.2 em baixas luzes.
- **Associação Imediata via Windows Color System (`WCS` em `CURRENT_USER`)**:
  - Resolve `(source_adapter_id, source_id)` via `QueryDisplayConfig` + `DisplayConfigGetDeviceInfo`, registra o `.icm` no spooler com `InstallColorProfileW` e ativa imediatamente no DWM/DXGI via `ColorProfileAddDisplayAssociation` e `ColorProfileSetDisplayDefaultAssociation` (`CPST_EXTENDED_DISPLAY_COLOR_MODE` em `WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER`).
  - Snapshot protegido persistido em `app_state.json` (`app_data_dir`), impedindo que perfis `LumaSync_*` sobrescrevam o backup original e permitindo **Restaurar Original em 1 Clique** ou exportar o `.icm`.
- **Janela Nativa de Teste Visual `Direct3D 11 / DXGI HDR10`**:
  - Cria uma janela Win32 + Direct3D 11 (`D3D11CreateDevice`) não-bloqueante com `IDXGISwapChain3::SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)`, formato `DXGI_FORMAT_R10G10B10A2_UNORM` e metadados `DXGI_HDR_METADATA_TYPE_HDR10`.
  - Renderiza padrões codificados na curva inversa exata **SMPTE ST.2084 PQ** (`75%` a `108%` de `max_nits` com borda guia 1 px em `200 nits` PQ para clipping branco, degraus acima de `min_nits` para sombras e gamut BT.2020), com alternância via tecla `Espaço`, fechamento por `ESC`/clique e fallback em PNG 16-bit com chunk `cICP [9, 16, 0, 1]`.
- **Monitoramento Reativo & DDC/CI Seguro**:
  - Watcher Win32 (`WM_DISPLAYCHANGE` / `WM_SETTINGCHANGE`) que atualiza automaticamente a telemetria HDR/SDR na interface.
  - Leitura segura DDC/CI via `dxva2.dll` (`VCP 0x10` / `0x12`) com normalização proporcional pelo `max_value` do monitor e detecção de bloqueio de firmware HDR sem alterar o brilho físico automaticamente.

---

## Arquitetura do Projeto

```text
AutoHDR-Calibrator/
├── AGENTS.md                           # Regras de arquitetura Rust/FFI, RAII e ICC v4/MHC2
├── LICENSE                             # Licença MIT
├── package.json                        # Scripts Vite / Tauri CLI e dependências React
├── vite.config.ts                      # Configuração Vite + Tailwind CSS v4
├── src/                                # Frontend React + TypeScript
│   ├── App.tsx                         # Orquestração de estado, eventos Tauri e fonte única de verdade
│   ├── api.ts                          # Invocações IPC tipadas para o backend Rust
│   ├── types.ts                        # Contratos TypeScript sincronizados com structs Rust
│   └── components/
│       ├── MonitorDiagnosticCard.tsx   # Telemetria DXGI/EDID, toggle HDR, alerta 8-bit e DDC/CI
│       ├── AutoCalibrationPanel.tsx    # Pipeline automático em 4 etapas com progresso ao vivo
│       ├── FineTuningPanel.tsx         # Sliders em tempo real (Min/Max/FF Nits, Saturação, SDR, LUT)
│       ├── VisualTestModal.tsx         # Controles de teste visual + janela nativa DXGI HDR10 / PNG cICP
│       └── ProfilesBackupPanel.tsx     # Perfis WCS ativos, backup protegido, exportação .icm e DB
└── src-tauri/                          # Backend nativo Rust (Tauri v2)
    ├── Cargo.toml                      # Dependências windows 0.58, byteorder, png, thiserror, tauri 2
    ├── tauri.conf.json                 # Identificador com.lumasync.hdr, janela e bundle resources/*
    ├── resources/
    │   └── panels.json                 # Banco local de painéis calibrados (EDID ID + DCI-P3)
    └── src/
        ├── main.rs                     # Entry point Windows
        ├── lib.rs                      # Comandos Tauri, AppState e inicialização do watcher
        ├── error.rs                    # AppError unificado via thiserror
        ├── display/
        │   ├── dxgi_probe.rs           # IDXGIOutput6::GetDesc1 + QueryDisplayConfig + GDI Hz
        │   ├── edid_parser.rs          # Parser binário EDID + CTA-861 (0x06/0x05) + Registro RAII
        │   ├── ddc_controller.rs       # Wrapper seguro dxva2.dll com RAII e escala max_value
        │   ├── display_watcher.rs      # Watcher nativo WM_DISPLAYCHANGE / WM_SETTINGCHANGE
        │   └── hdr_test_window.rs      # Janela nativa D3D11 + DXGI HDR10 (R10G10B10A2 + ST.2084 PQ)
        └── calibration/
            ├── panel_db.rs             # Carregamento e correspondência do panels.json
            ├── solver.rs               # Cálculo unificado de luminância e saturação DCI-P3
            ├── mhc2_builder.rs         # Gerador binário ICC v4.3 Big-Endian + chad + MHC2
            ├── hdr_pattern.rs          # Gerador PNG RGB 16-bit com chunk cICP [9, 16, 0, 1]
            ├── state_store.rs          # Persistência protegida de backup (app_state.json)
            └── wcs_installer.rs        # WCS CURRENT_USER (InstallColorProfileW / ColorProfile*)
```

---

## Pré-requisitos

- **Sistema Operacional**: Windows 11 (22H2+ recomendado, com suporte a WCS *Extended Display Color Mode* e DXGI 1.6).
- **Node.js**: v20+ (com `npm`).
- **Rust Toolchain**: `rustc` + `cargo` (alvo `x86_64-pc-windows-msvc`) com **Visual Studio Build Tools (C++ Desktop Development)**.
- **Microsoft Edge WebView2 Runtime**: já incluso nativamente no Windows 11.

---

## Instalação e Comandos

### 1. Instalar dependências do frontend
```powershell
npm install
```

### 2. Executar testes unitários do backend Rust
```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

### 3. Executar em modo de desenvolvimento
```powershell
npm run tauri dev
```

### 4. Gerar o executável e instalador otimizado de produção (`.msi` / `.exe`)
```powershell
npm run tauri build
```

Os artefatos finais de instalação serão gerados em `src-tauri/target/release/bundle/`.

---

## Licença

Distribuído sob a licença **MIT**. Consulte [LICENSE](LICENSE) para mais informações.
