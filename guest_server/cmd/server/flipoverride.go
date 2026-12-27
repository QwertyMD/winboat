//go:build windows

package main

import (
	"errors"
	"log"
	"strings"

	"golang.org/x/sys/windows/registry"
)

// WinBoat v0.11.0's driver setup ran Guesthouse's window-speed.ps1, which has Windows move every
// program's windowed Direct3D drawing to the flip model. A flip model window can't be see-through,
// so programs that draw menus or previews on transparent windows, such as CapCut, showed black.
const flipOverridePrefix = "guesthouse-window-speed-"

// The second is what 32-bit programs read.
var flipOverrideKeys = []string{
	`SOFTWARE\Microsoft\Direct3D`,
	`SOFTWARE\WOW6432Node\Microsoft\Direct3D`,
}

// removeFlipOverrides deletes those entries, and only those. A program reads them when it starts.
func removeFlipOverrides() {
	for _, path := range flipOverrideKeys {
		removed, err := removeSubkeys(path, flipOverridePrefix)
		if err != nil {
			log.Printf("Removing flip model overrides from %s failed: %v", path, err)
		}
		if removed > 0 {
			log.Printf("Removed %d flip model overrides from %s", removed, path)
		}
	}
}

func removeSubkeys(path, prefix string) (int, error) {
	key, err := registry.OpenKey(registry.LOCAL_MACHINE, path, registry.ENUMERATE_SUB_KEYS)
	if errors.Is(err, registry.ErrNotExist) {
		return 0, nil
	}
	if err != nil {
		return 0, err
	}
	defer key.Close()
	names, err := key.ReadSubKeyNames(-1)
	if err != nil {
		return 0, err
	}
	removed := 0
	for _, name := range names {
		if !strings.HasPrefix(name, prefix) {
			continue
		}
		if err := registry.DeleteKey(key, name); err != nil {
			return removed, err
		}
		removed++
	}
	return removed, nil
}
