<div align="center">
  <img src="src-tauri/icons/128x128.png" width="96" alt="LumaSync HDR" />
  <h1>LumaSync HDR</h1>
  <p><strong>Calibrador automático de HDR para Windows 11 baseado em telemetria real de hardware (DXGI 1.6, EDID CTA-861, ICC v4 MHC2 e teste visual nativo D3D11 HDR10).</strong></p>

  <p>
    <img src="https://img.shields.io/badge/Windows%2011-0078D6?style=for-the-badge&logo=windows11&logoColor=white" alt="Windows 11" />
    <img src="https://img.shields.io/badge/Vers%C3%A3o-v1.1.0-06B6D4?style=for-the-badge" alt="v1.1.0" />
    <img src="https://img.shields.io/badge/Tauri%20v2-24C8D8?style=for-the-badge&logo=tauri&logoColor=0B111A" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
    <img src="https://img.shields.io/badge/DirectX%2011%20%7C%20DXGI%201.6-107C10?style=for-the-badge&logo=xbox&logoColor=white" alt="DirectX 11 / DXGI 1.6" />
    <img src="https://img.shields.io/badge/Licen%C3%A7a-MIT-F59E0B?style=for-the-badge" alt="Licença MIT" />
  </p>
</div>

---

## Por que o LumaSync HDR existe?

O subsistema **Windows 11 Advanced Color (HDR)** depende dos metadados estáticos anunciados pelo monitor no EDID e de perfis de calibração de hardware (`MHC2`). Na prática, a experiência padrão de fábrica costuma falhar em três pontos críticos:

1. **EDID genérico mentindo luminância (nits)**: monitores com certificação DisplayHDR 400/600 frequentemente anunciam picos irreais (como `1499 nits`) ou painéis QD-OLED reportam apenas `465 nits` no Windows, gerando **clipping prematuro em altas luzes** ou desperdiçando o alcance dinâmico real do painel.
2. ***Black crush* e cinzas lavados em painéis IPS/VA**: a transferência sRGB *piecewise* aplicada pelo compositor do Windows ao conteúdo SDR-em-HDR eleva os tons próximos ao preto, enquanto configurar piso `0.0 nits` em painéis LCD esmaga detalhes em cenas escuras.
3. **Desvios de saturação em BT.2020**: aplicar ganho cromático agressivo sem considerar a cobertura real **DCI-P3** do painel causa *clipping* de vermelhos/verdes e deslocamento do eixo neutro de cinzas.

O **LumaSync HDR** resolve esses problemas **sem exigir colorímetro físico**: combina telemetria real de hardware (`DXGI 1.6` + `EDID CTA-861`) com um banco de medições reais de painéis (`panels.json`), compila em memória um perfil binário **ICC v4 com tag proprietária `MHC2`**, associa imediatamente ao monitor no **Windows Color System (`WCS`)** e oferece uma **janela nativa Direct3D 11 HDR10** em `10-bit PQ ST.2084` para validar o ponto exato de clipping e sombras diretamente na tela.

---

## Novidades da v1.1.0

- **Suporte Multi-idiomas (`PT-BR` · `EN-US` · `ES-ES`)**: internacionalização completa com `i18next` + `react-i18next`, detecção automática do idioma do sistema, seletor rápido no cabeçalho e notas estruturadas do solver (`SolverNoteCode`) traduzidas dinamicamente.
- **Central de Jogos HDR**: monitoramento em baixa prioridade de executáveis via Win32 `CreateToolhelp32Snapshot` (polling a cada 3s), ativação/reversão automática do HDR do Windows ao abrir e fechar jogos, aplicação de preset por jogo e **Tradutor / Calculadora de Sliders In-Game** (Nits diretos ST.2084, Paper White + Peak Brightness, escala 0–100 e passos de exposição EV).
- **Hub de Presets & Comunidade**: presets locais rápidos (*Referência Fiel*, *Competitivo / Visibilidade*, *Cinema HDR*), importação/exportação `.lumasync.json`, sincronização assíncrona com [`community/presets.json`](community/presets.json) (com cache offline e filtro por `edid_id`) e compartilhamento direto via *GitHub Issue* pré-preenchida.
- **Curva PQ Interativa (Antes vs. Depois)**: gráfico SVG logarítmico na aba **Calibração** comparando o recorte EDID/DXGI bruto com a curva calibrada MHC2.
- **System Tray, Driver Guard & Autostart**: bandeja nativa do Windows (*Abrir*, *Alternar HDR Windows*, *Reaplicar Calibração Atual*, *Sair*), opção de minimizar para a bandeja ao fechar, **Driver Guard** que reaplica automaticamente o perfil `LumaSync_*.icm` se um update de driver resetar o WCS, e toggle *Iniciar com o Windows* via Registro (`HKCU\...\Run`).

---

## Interface & Validação HDR10

### Painel Principal de Telemetria e Calibração
![Dashboard LumaSync HDR](docs/screenshots/dashboard.png)

### Janela Nativa Direct3D 11 / DXGI HDR10 (`R10G10B10A2_UNORM` · `SMPTE ST.2084 PQ`)
![Teste Visual DXGI HDR10](docs/screenshots/hdr-test.png)

> **Dica durante o teste visual nativo:** pressione **`Espaço`** para alternar instantaneamente entre **Clipping Branco** (`75%`–`108%` de `Max Nits`, com borda guia de 1 px em `200 nits` PQ) e **Detalhes em Preto (`Min Nits`)**, ou pressione **`ESC` / clique na janela** para fechar.

---

## Arquitetura Técnica

Todo código `unsafe` de FFI Win32 é encapsulado em funções seguras que retornam `Result<T, AppError>` via `thiserror`, com liberação determinística de handles (`RegCloseKey`, `DestroyPhysicalMonitors`, `LocalFree`, `DestroyWindow`) via **RAII (`Drop`)**.

| Camada / Módulo | Tecnologia & APIs Nativas | Responsabilidade |
| :--- | :--- | :--- |
| **Telemetria DXGI 1.6** | `CreateDXGIFactory1` → `IDXGIAdapter1` → `IDXGIOutput6::GetDesc1` + `QueryDisplayConfig` | Coleta resolução, taxa de atualização, bits por canal (com alerta para `8-bit` em HDR), espaço de cor, luminâncias DXGI, nível SDR e primárias CIE 1931 reais. |
| **Parser EDID CTA-861** | `HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY\...\EDID` (`RegOpenKeyExW` RAII) | Decodifica Manufacturer ID, Product Code, Monitor Name (`0xFC`), Colorimetry (`0x05`) e **HDR Static Metadata Data Block (`0x06`)**. |
| **Solver & Banco de Painéis** | `src-tauri/resources/panels.json` + cálculo de área CIE 1931 | Unifica os parâmetros alvo entre cards e sliders, limita ganho cromático proporcionalmente à cobertura **DCI-P3** (ex.: `+14%` máx. para 88% DCI-P3) e compara pico real vs. EDID. |
| **Compilador Binário ICC v4 + MHC2** | `byteorder::BigEndian` + `s15Fixed16Number` + `chad` (Bradford D50) | Constrói o arquivo `.icm` com todas as 13 tags obrigatórias alinhadas em 4 bytes e a tag privada Microsoft `MHC2` (ST.2086, matriz 3×4 preservando neutros e 1D LUT 1024-pt sRGB → Gamma 2.2). |
| **Associação WCS `CURRENT_USER`** | `InstallColorProfileW`, `ColorProfileAddDisplayAssociation`, `ColorProfileSetDisplayDefaultAssociation` | Resolve `(source_adapter_id, source_id)` via `QueryDisplayConfig` e ativa o `.icm` imediatamente em `CPST_EXTENDED_DISPLAY_COLOR_MODE`, com snapshot protegido em `app_state.json` e restauração em 1 clique. |
| **SwapChain Nativo D3D11 HDR10** | `D3D11CreateDevice` + `IDXGISwapChain3::SetColorSpace1(G2084_NONE_P2020)` + `IDXGISwapChain4::SetHDRMetaData` | Renderiza padrões reais em `DXGI_FORMAT_R10G10B10A2_UNORM` com curva inversa exata **SMPTE ST.2084 PQ** em thread não-bloqueante, superando o limite SDR (`80 nits`) do WebView2. |
| **Watcher `WM_DISPLAYCHANGE`** | Janela Win32 oculta (`WM_DISPLAYCHANGE` / `WM_SETTINGCHANGE`) + `dxva2.dll` leitura segura | Atualiza automaticamente a telemetria HDR/SDR na interface e normaliza leituras DDC/CI (`VCP 0x10` / `0x12`) pela escala `max_value` do monitor, sem alterar o brilho físico automaticamente. |

---

## Instalação Rápida

1. Acesse a aba **[Releases](../../releases)** deste repositório.
2. Baixe o instalador **`LumaSync HDR_1.1.0_x64-setup.exe`** (NSIS) ou **`LumaSync HDR_1.1.0_x64_en-US.msi`** (Windows Installer).
3. Execute o instalador no **Windows 11** e abra o **LumaSync HDR**.
4. Clique em **"Calibrar Automaticamente"** (ou ajuste em tempo real com **"Teste Visual (Clipping)"** e clique em **"Aplicar no Windows (MHC2)"**).

> **Observação:** caso a instalação do arquivo `.icm` em `C:\Windows\System32\spool\drivers\color\` exija elevação no seu sistema, execute o aplicativo como **Administrador**.

---

## Compilação Local

### Pré-requisitos
- **Windows 11** (64-bit)
- **Node.js 20+** (`npm`)
- **Rust MSVC** (`x86_64-pc-windows-msvc`) + **Visual Studio Build Tools (C++ Desktop Development)**
- **WebView2 Runtime** (incluso no Windows 11)

### Comandos
```powershell
# 1. Instalar dependências do frontend
npm install

# 2. Executar testes unitários do backend Rust (EDID, Solver, State Store, ICC v4 MHC2, PQ ST.2084)
cargo test --manifest-path src-tauri/Cargo.toml

# 3. Rodar em modo de desenvolvimento
npm run tauri dev

# 4. Compilar instaladores otimizados (.exe e .msi)
npm run tauri build
```

Os instaladores finais serão gerados em `src-tauri/target/release/bundle/`.

---

## Contribuindo

Quer adicionar as medições reais do seu monitor ao banco local `panels.json`? Confira o guia passo a passo em [CONTRIBUTING.md](CONTRIBUTING.md).

## Licença

Distribuído sob a licença **MIT** — veja o arquivo [LICENSE](LICENSE) para detalhes.
