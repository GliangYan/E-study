"""Settings: what is rejected, and that every problem is reported at once."""

from __future__ import annotations

import socket
from pathlib import Path

import pytest

from app.config import INTERNAL_TOKEN_VARIABLE, Settings, SettingsError, is_placeholder_secret
from tests.conftest import VALID_TOKEN, make_settings

# Synthetic values accepted by the configuration rules. No live services are used.
A_KEY = "test-only-llm"
ANOTHER_KEY = "test-only-media"


def problem_keys(error: SettingsError) -> list[str]:
    return [key for key, _ in error.problems]


def test_db_socket_only_for_managed_mysql(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    # Relative paths keep the socket name under the platform limit.
    monkeypatch.chdir(tmp_path)
    settings = make_settings(local_data_dir=Path("."))
    assert settings.db_socket is None
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind("mysql.sock")
        assert settings.db_socket == "mysql.sock"
        assert settings.model_copy(update={"db_host": "db.example.org"}).db_socket is None
        assert settings.model_copy(update={"db_port": 3306}).db_socket is None


def test_rejects_missing_token() -> None:
    with pytest.raises(SettingsError) as caught:
        Settings(_env_file=None, internal_token="")

    assert problem_keys(caught.value) == [INTERNAL_TOKEN_VARIABLE]


def test_rejects_placeholder_token() -> None:
    with pytest.raises(SettingsError) as caught:
        Settings(_env_file=None, internal_token="changeme-changeme-changeme-changeme")

    assert "占位值" in caught.value.problems[0][1]


def test_rejects_short_token() -> None:
    with pytest.raises(SettingsError) as caught:
        Settings(_env_file=None, internal_token="only-sixteen-char")

    assert "32" in caught.value.problems[0][1]


def test_lists_every_problem_at_once() -> None:
    with pytest.raises(SettingsError) as caught:
        Settings(
            _env_file=None,
            internal_token="x",
            host="0.0.0.0",
            port=0,
            log_level="LOUD",
            llm_base_url="ftp://models",
            dashscope_base_url="dashscope.aliyuncs.com",
            llm_timeout_seconds=0,
            image_timeout_seconds=601,
            tts_timeout_seconds=-1,
            llm_api_key="your-api-key",
            dashscope_api_key="sk-changeme",
        )

    assert problem_keys(caught.value) == [
        "AI_HOST",
        "AI_PORT",
        "AI_LOG_LEVEL",
        INTERNAL_TOKEN_VARIABLE,
        "AI_LLM_BASE_URL",
        "AI_DASHSCOPE_BASE_URL",
        "AI_LLM_API_KEY",
        "AI_DASHSCOPE_API_KEY",
        "AI_LLM_TIMEOUT_SECONDS",
        "AI_IMAGE_TIMEOUT_SECONDS",
        "AI_TTS_TIMEOUT_SECONDS",
    ]


def test_rejects_non_loopback_host() -> None:
    with pytest.raises(SettingsError) as caught:
        make_settings(host="192.168.1.10")

    assert problem_keys(caught.value) == ["AI_HOST"]


def test_rejects_test_secret_in_production() -> None:
    test_token = "test-only-internal-token-0123456789abcdef"
    with pytest.raises(SettingsError) as caught:
        make_settings(env="production", internal_token=test_token)

    assert problem_keys(caught.value) == [INTERNAL_TOKEN_VARIABLE]
    # The same value is fine where it belongs.
    assert make_settings(env="test", internal_token=test_token).env == "test"


def test_accepts_valid_settings() -> None:
    settings = make_settings()

    assert settings.port == 8001
    assert settings.host == "127.0.0.1"


def test_secret_never_appears_in_repr_or_str() -> None:
    settings = make_settings(llm_api_key="sk-super-secret-value")

    for rendered in (repr(settings), str(settings), str(settings.model_dump())):
        assert VALID_TOKEN not in rendered
        assert "sk-super-secret-value" not in rendered


def test_reads_the_token_under_the_name_shared_with_the_backend(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv(INTERNAL_TOKEN_VARIABLE, VALID_TOKEN)

    settings = Settings(_env_file=None)

    assert settings.internal_token.get_secret_value() == VALID_TOKEN


def test_reports_an_unparseable_value_by_its_variable_name(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv(INTERNAL_TOKEN_VARIABLE, VALID_TOKEN)
    monkeypatch.setenv("AI_PORT", "not-a-number")

    with pytest.raises(SettingsError) as caught:
        Settings.load()

    assert problem_keys(caught.value) == ["AI_PORT"]


def test_load_reads_the_repository_env_file(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    env_file = tmp_path / ".env"
    env_file.write_text(
        f"{INTERNAL_TOKEN_VARIABLE}={VALID_TOKEN}\nAI_PORT=9001\n", encoding="utf-8"
    )
    monkeypatch.setenv("ESTUDY_ENV_FILE", str(env_file))

    settings = Settings.load()

    assert settings.port == 9001
    assert settings.internal_token.get_secret_value() == VALID_TOKEN


# ---- the models -----------------------------------------------------------------


def test_the_defaults_are_the_cloud_models_and_no_key_yet() -> None:
    settings = make_settings()

    assert settings.llm_provider == "openai"
    assert settings.llm_base_url == "https://dashscope.aliyuncs.com/compatible-mode/v1"
    assert settings.llm_model == "qwen3.7-flash"
    assert settings.image_model == "z-image-turbo"
    assert settings.tts_model == "qwen3-tts-flash"
    assert settings.llm_api_key is None
    assert settings.dashscope_api_key is None


def test_an_empty_key_line_means_there_is_no_key() -> None:
    # `.env` carries a key as an empty line until there is one.
    settings = make_settings(llm_api_key="  ", dashscope_api_key="")

    assert settings.llm_api_key is None
    assert settings.dashscope_api_key is None
    assert settings.media_key is None


def test_one_key_is_enough_for_all_three_models() -> None:
    # Illustrations and speech are on Bailian by default, where the same key
    # opens them: nothing is left to fill in.
    settings = make_settings(llm_api_key=A_KEY)

    assert settings.media_key == A_KEY


def test_a_key_of_their_own_opens_illustrations_and_speech() -> None:
    # For when the dialogue has moved to another provider.
    settings = make_settings(llm_api_key=A_KEY, dashscope_api_key=ANOTHER_KEY)

    assert settings.media_key == ANOTHER_KEY


def test_a_placeholder_key_is_refused_and_named() -> None:
    with pytest.raises(SettingsError) as caught:
        make_settings(llm_api_key="your-api-key-here", dashscope_api_key="sk-changeme")

    assert problem_keys(caught.value) == ["AI_LLM_API_KEY", "AI_DASHSCOPE_API_KEY"]


def test_three_voices_are_named_one_for_each_speaker() -> None:
    settings = make_settings()

    assert settings.tts_voice_other_female == "Jennifer"
    assert settings.tts_voice_other_male == "Aiden"
    assert settings.tts_voice_player == "Ethan"


def test_names_from_before_the_cloud_models_are_still_understood() -> None:
    # An `.env` written before this version still starts; it simply has no voice.
    gone = make_settings(tts_provider="piper")
    moved = make_settings(tts_provider="openai")

    assert gone.tts_provider == "none"
    assert moved.tts_provider == "dashscope"


def test_placeholder_detection() -> None:
    for placeholder in ("", "changeme", "CHANGE-ME", "__GENERATE__", "your-secret-here", "todo"):
        assert is_placeholder_secret(placeholder), placeholder
    for real in (VALID_TOKEN, "test-only-0123456789-_-0123456789"):
        assert not is_placeholder_secret(real), real
