import type { LlmProviderConfigPayload } from '@/lib/api';

/**
 * Resolve form fields to process env (Anthropic-compatible).
 * Optional model fields fall back to `MODEL` when empty or whitespace.
 */
export function resolveAnthropicEnv(c: LlmProviderConfigPayload): Record<string, string> {
  const model = c.model.trim();
  const pick = (v: string | undefined) => {
    const t = v?.trim();
    return t ? t : model;
  };
  return {
    ANTHROPIC_BASE_URL: c.baseUrl.trim(),
    ANTHROPIC_AUTH_TOKEN: c.authToken.trim(),
    ANTHROPIC_MODEL: model,
    ANTHROPIC_SMALL_FAST_MODEL: pick(c.smallFastModel),
    ANTHROPIC_DEFAULT_HAIKU_MODEL: pick(c.defaultHaikuModel),
    ANTHROPIC_DEFAULT_SONNET_MODEL: pick(c.defaultSonnetModel),
    ANTHROPIC_DEFAULT_OPUS_MODEL: pick(c.defaultOpusModel),
  };
}

export function emptyLlmProviderConfig(): LlmProviderConfigPayload {
  return {
    baseUrl: '',
    authToken: '',
    model: '',
    smallFastModel: '',
    defaultHaikuModel: '',
    defaultSonnetModel: '',
    defaultOpusModel: '',
  };
}
