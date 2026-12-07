# Contribuindo com o LumaSync HDR

Contribuições são muito bem-vindas — especialmente a adição de **medições reais de hardware** de novos monitores ao banco local [`src-tauri/resources/panels.json`](src-tauri/resources/panels.json).

---

## Como Adicionar um Novo Monitor ao `panels.json`

### 1. Descubra o `EDID ID` exato do seu monitor
1. Abra o **LumaSync HDR** no Windows 11.
2. No card principal do monitor, copie o código exibido na tag **`EDID XXXXXXX`** (exemplo: `SAM7023`, `DELA1D5`, `GSM5BBF`).
3. Opcionalmente, você também pode conferir o nome reportado na tag `0xFC` (ex.: `Odyssey G7`, `AW3423DWF`) para incluir em `name_patterns`.

### 2. Reúna medições confiáveis do painel
Para manter a precisão do calibrador, utilize dados medidos por colorímetro próprio ou reviews técnicos confiáveis (ex.: RTINGS, TFTCentral, Monitors Unboxed, HDTVTest):

- `real_min_nits`: piso de preto real em HDR (`0.0005` para OLED/QD-OLED/WOLED; `~0.02–0.05` para VA/FALD; `~0.25–0.35` para IPS sem local dimming).
- `real_max_nits`: pico real de brilho sustentado em janela 2%–10% (onde o monitor efetivamente faz *clipping*).
- `real_max_full_frame_nits`: brilho sustentado em janela 100% APL (tela branca inteira).
- `dci_p3_coverage`: cobertura percentual real do espaço **DCI-P3** (ex.: `88.0`, `95.0`, `99.0`). O solver usa esse valor para limitar a saturação automática sem *clipping* de cor.
- `recommended_saturation_boost`: ganho sugerido (`0.0` a `20.0`, respeitando o teto proporcional ao `dci_p3_coverage`).
- `recommended_sdr_brightness`: brilho recomendado para conteúdo SDR no desktop em modo HDR (`200.0` a `240.0` nits).

### 3. Adicione a entrada em `src-tauri/resources/panels.json`
Exemplo de entrada válida:

```json
{
  "edid_id": "SAM7023",
  "edid_aliases": ["SAM701E", "SAM7022"],
  "name_patterns": ["Odyssey G7", "LC32G7"],
  "brand": "Samsung",
  "model": "Odyssey G7 32\" QHD (VA 240Hz)",
  "panel_type": "VA Curvo (Edge Local Dimming 8 zonas)",
  "real_min_nits": 0.045,
  "real_max_nits": 600.0,
  "real_max_full_frame_nits": 420.0,
  "dci_p3_coverage": 95.0,
  "recommended_saturation_boost": 18.0,
  "recommended_sdr_brightness": 220.0,
  "native_gamut": "DCI-P3 95%",
  "notes": "Resumo técnico sobre o comportamento HDR/EOTF e divergências de EDID do painel."
}
```

### 4. Valide antes de abrir o Pull Request
Execute os testes unitários e a verificação de compilação para garantir que o JSON está válido e todas as regras do solver passam:

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
npm run build
```

### Diretrizes de Código
- **Nunca** introduza dados simulados (*mocks*) ou *placeholders* nas chamadas Win32, DXGI, EDID ou WCS.
- Todo código `unsafe` deve estar encapsulado em funções seguras retornando `Result<T, AppError>` (`thiserror`), com liberação de handles via **RAII (`Drop`)**.
- Consulte [`AGENTS.md`](AGENTS.md) para detalhes arquiteturais completos.
