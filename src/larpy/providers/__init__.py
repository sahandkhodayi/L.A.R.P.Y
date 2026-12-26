"""Chat provider adapters and the provider factory."""

from __future__ import annotations

from larpy.config import Settings
from larpy.errors import ConfigError
from larpy.providers.base import ChatProvider, ProviderCapabilities
from larpy.providers.openai_compatible import OpenAICompatibleProvider

__all__ = [
    "ChatProvider",
    "OpenAICompatibleProvider",
    "ProviderCapabilities",
    "create_provider",
]


def create_provider(settings: Settings) -> ChatProvider:
    """Create the configured chat provider adapter."""
    if settings.provider == "openai_compatible":
        return OpenAICompatibleProvider(
            base_url=settings.base_url,
            api_key=settings.api_key,
            timeout=settings.request_timeout,
            vision_model=(
                settings.vision_model
                if settings.vision_provider == "openai_compatible"
                else None
            ),
        )
    raise ConfigError(
        f"Unsupported provider {settings.provider!r}. Supported providers: openai_compatible."
    )
