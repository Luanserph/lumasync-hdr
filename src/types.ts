export interface ChromaticityPoint {
  x: number;
  y: number;
}

export interface DisplayPrimaries {
  red: ChromaticityPoint;
  green: ChromaticityPoint;
  blue: ChromaticityPoint;
  white_point: ChromaticityPoint;
}

export interface DxgiDisplayInfo {
  id: string;
  device_name: string;
  friendly_name: string;
  monitor_device_path: string | null;
  adapter_name: string;
  adapter_vendor_id: number;
  adapter_device_id: number;
  adapter_luid_low: number;
  adapter_luid_high: number;
  source_id: number;
  target_id: number;
  hmonitor: number;
  is_primary: boolean;
  width: number;
  height: number;
  refresh_rate_hz: number;
  bits_per_color: number;
  color_space: string;
  color_space_code: number;
  hdr_supported: boolean;
  hdr_enabled: boolean;
  wide_color_enforced: boolean;
  sdr_white_level_nits: number;
  min_luminance: number;
  max_luminance: number;
  max_full_frame_luminance: number;
  primaries: DisplayPrimaries;
}

export interface EdidChromaticity {
  red_x: number;
  red_y: number;
  green_x: number;
  green_y: number;
  blue_x: number;
  blue_y: number;
  white_x: number;
  white_y: number;
}

export interface HdrStaticMetadata {
  eotf_sdr: boolean;
  eotf_hdr_gamma: boolean;
  eotf_smpte_st2084_pq: boolean;
  eotf_hlg: boolean;
  static_metadata_type1: boolean;
  raw_max_luminance: number | null;
  raw_max_frame_avg_luminance: number | null;
  raw_min_luminance: number | null;
  max_luminance_nits: number | null;
  max_frame_avg_luminance_nits: number | null;
  min_luminance_nits: number | null;
}

export interface EdidColorimetry {
  bt2020_rgb: boolean;
  bt2020_ycc: boolean;
  dci_p3: boolean;
}

export interface EdidInfo {
  manufacturer_id: string;
  product_code: number;
  product_code_hex: string;
  edid_id: string;
  monitor_name: string | null;
  serial_text: string | null;
  serial_number: number;
  manufacture_week: number;
  manufacture_year: number;
  edid_version: string;
  gamma: number | null;
  width_cm: number;
  height_cm: number;
  chromaticity: EdidChromaticity;
  extension_count: number;
  checksum_valid: boolean;
  hdr_static_metadata: HdrStaticMetadata | null;
  colorimetry: EdidColorimetry | null;
  raw_length: number;
}

export interface VcpValue {
  current: number;
  max: number;
  raw_current: number;
  raw_max: number;
}

export interface DdcState {
  supported: boolean;
  locked_in_hdr: boolean;
  osd_brightness_locked_by_hdr: boolean;
  physical_monitor_name: string | null;
  brightness: VcpValue | null;
  contrast: VcpValue | null;
  message: string;
}

export interface WcsDisplayColorState {
  active_hdr_profile: string | null;
  associated_profiles: string[];
  scope: string;
}

export interface DisplayBackupState {
  display_id: string;
  original_hdr_profile: string | null;
  original_osd_brightness: number | null;
  installed_profile_name: string | null;
  installed_profile_path: string | null;
  last_applied_params?: CalibrationParameters | null;
  hdr_brightness_managed: boolean;
}

export type MatchSource = "exact_edid" | "model_pattern" | "edid_heuristic";

export type SolverNoteCode =
  | "preset_hardware_profile"
  | "edid_peak_divergence"
  | "edid_suspicious_peak_clamped"
  | "heuristic_edid_fallback"
  | "oled_black_floor_detected"
  | "gamut_saturation_capped";

export interface SolverNote {
  code: SolverNoteCode;
  params: Record<string, string | number | boolean>;
}

export interface CalibrationParameters {
  min_nits: number;
  max_nits: number;
  max_full_frame_nits: number;
  saturation_boost: number;
  sdr_content_brightness: number;
  sdr_gamma_fix: boolean;
}

export interface SolverReport {
  match_source: MatchSource;
  matched_model: string;
  panel_type: string;
  native_gamut: string;
  dci_p3_coverage: number;
  edid_reported_peak_nits: number | null;
  dxgi_reported_peak_nits: number;
  real_peak_nits: number;
  edid_delta_nits: number | null;
  recommended: CalibrationParameters;
  structured_notes: SolverNote[];
}

export interface MonitorDiagnostic {
  dxgi: DxgiDisplayInfo;
  edid: EdidInfo | null;
  ddc: DdcState;
  wcs: WcsDisplayColorState;
  solver: SolverReport;
  backup: DisplayBackupState | null;
}

export interface CalibrationStepEvent {
  step: "detect" | "solve" | "build" | "install";
  status: "pending" | "running" | "done" | "error";
  detail: string;
}

export interface DisplayHdrChangedEvent {
  display_id: string;
  device_name: string;
  hdr_enabled: boolean;
  osd_action: string | null;
}

export interface DriverGuardEvent {
  display_id: string;
  device_name: string;
  profile_name: string;
  previous_detected: string | null;
}

export interface GameProfile {
  id: string;
  name: string;
  exe_name: string;
  exe_path: string | null;
  auto_enable_hdr: boolean;
  revert_hdr_on_exit: boolean;
  preset_id: string | null;
  enabled: boolean;
}

export interface RunningProcessInfo {
  exe_name: string;
  pid: number;
}

export interface GameWatcherEvent {
  kind: "launched" | "exited";
  game_id: string;
  game_name: string;
  exe_name: string;
  hdr_changed: boolean;
  preset_applied: string | null;
}

export interface SavedPreset {
  id: string;
  name: string;
  edid_id: string | null;
  author: string | null;
  description: string | null;
  params: CalibrationParameters;
}

export interface CommunityPreset {
  id: string;
  edid_id: string;
  monitor_name: string;
  title: string;
  author: string;
  description: string;
  params: CalibrationParameters;
}

export interface CommunityPresetsFile {
  schema_version: string;
  updated_at: string;
  presets: CommunityPreset[];
}

export interface SystemSettingsView {
  minimize_to_tray: boolean;
  driver_guard_enabled: boolean;
  autostart_enabled: boolean;
}

export interface CalibrationResult {
  display_id: string;
  profile_name: string;
  installed_path: string;
  icm_size_bytes: number;
  parameters: CalibrationParameters;
  backup: DisplayBackupState;
  wcs: WcsDisplayColorState;
  ddc: DdcState;
  osd_brightness_note: string | null;
}

export interface PanelPreset {
  edid_id: string;
  edid_aliases: string[];
  name_patterns: string[];
  brand: string;
  model: string;
  panel_type: string;
  real_min_nits: number;
  real_max_nits: number;
  real_max_full_frame_nits: number;
  dci_p3_coverage: number;
  recommended_saturation_boost: number;
  recommended_sdr_brightness: number;
  native_gamut: string;
  notes: string;
}
