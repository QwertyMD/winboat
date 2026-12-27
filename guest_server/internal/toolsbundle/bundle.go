// Package toolsbundle holds the Guesthouse guest tools the host sends to the Guest Server.
package toolsbundle

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"strings"
)

// Bundle is the request body. File contents travel as base64 in the JSON.
type Bundle struct {
	Version string `json:"version"`
	// Token is the secret the desktop viewer sends with each request to the agent.
	Token string `json:"token"`
	// Scripts are run by the install and not kept in the guest.
	Scripts map[string][]byte `json:"scripts"`
	// Files are installed, or replaced when they differ.
	Files map[string][]byte `json:"files"`
	// Refresh files replace existing copies only.
	Refresh map[string][]byte `json:"refresh"`
}

var (
	versionPattern  = regexp.MustCompile(`^[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$`)
	tokenPattern    = regexp.MustCompile(`^[0-9A-Za-z-]{16,128}$`)
	namePattern     = regexp.MustCompile(`^[0-9A-Za-z][0-9A-Za-z._-]*$`)
	requiredScripts = []string{"guest-rights.ps1", "guest-tools.ps1"}
)

// Validate rejects bundles that are incomplete or name files outside their folder.
func (b *Bundle) Validate() error {
	if !versionPattern.MatchString(b.Version) {
		return errors.New("bad version")
	}
	if !tokenPattern.MatchString(b.Token) {
		return errors.New("bad token")
	}
	for _, name := range requiredScripts {
		if len(b.Scripts[name]) == 0 {
			return fmt.Errorf("missing script %s", name)
		}
	}
	if len(b.Files) == 0 {
		return errors.New("no files")
	}
	for name := range b.Scripts {
		if !namePattern.MatchString(name) {
			return fmt.Errorf("bad script name %q", name)
		}
	}
	for _, group := range []map[string][]byte{b.Files, b.Refresh} {
		for name := range group {
			for _, part := range strings.Split(name, "/") {
				if !namePattern.MatchString(part) {
					return fmt.Errorf("bad file name %q", name)
				}
			}
		}
	}
	return nil
}

// WriteTo lays the bundle out in a new folder: scripts and token at the top, then files\ and refresh\.
func (b *Bundle) WriteTo(stage string) error {
	groups := []struct {
		dir   string
		files map[string][]byte
	}{
		{stage, b.Scripts},
		{stage, map[string][]byte{"token": []byte(b.Token)}},
		{filepath.Join(stage, "files"), b.Files},
		{filepath.Join(stage, "refresh"), b.Refresh},
	}
	for _, group := range groups {
		if err := os.MkdirAll(group.dir, 0o700); err != nil {
			return err
		}
		for name, content := range group.files {
			path := filepath.Join(group.dir, filepath.FromSlash(name))
			if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
				return err
			}
			if err := os.WriteFile(path, content, 0o600); err != nil {
				return err
			}
		}
	}
	return nil
}
