"""The GObject libraries, each at the version this helper is written for."""

import gi

gi.require_version("GLib", "2.0")
gi.require_version("Gio", "2.0")
gi.require_version("Soup", "3.0")
gi.require_version("WPEWebKit", "2.0")
gi.require_version("WPEPlatform", "2.0")
gi.require_version("WPEPlatformHeadless", "2.0")

from gi.repository import Gio, GLib, Soup
from gi.repository import WPEPlatform as Platform
from gi.repository import WPEPlatformHeadless as Headless
from gi.repository import WPEWebKit as WebKit

__all__ = ["GLib", "Gio", "Headless", "Platform", "Soup", "WebKit"]
