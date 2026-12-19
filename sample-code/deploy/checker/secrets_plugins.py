"""Custom detect-secrets regex plugins (loaded by file path from scan.py)."""
import re

from detect_secrets.plugins.base import RegexBasedDetector


class OpenAIKey(RegexBasedDetector):
    secret_type = "OpenAI API Key"
    denylist = (re.compile(r"sk-(?!ant-)[A-Za-z0-9_-]{20,}"),)


class AnthropicKey(RegexBasedDetector):
    secret_type = "Anthropic API Key"
    denylist = (re.compile(r"sk-ant-[A-Za-z0-9_-]{20,}"),)


class GoogleApiKey(RegexBasedDetector):
    secret_type = "Google API Key"
    denylist = (re.compile(r"AIza[0-9A-Za-z_-]{35}"),)
