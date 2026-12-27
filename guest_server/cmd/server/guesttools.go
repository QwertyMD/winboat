//go:build windows

package main

import (
	"context"
	_ "embed"
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"winboat-guest/internal/toolsbundle"
)

//go:embed guesttools.ps1
var guestToolsScript []byte

// guestToolsMu keeps two installs from sharing the staging folder.
var guestToolsMu sync.Mutex

const (
	maxGuestToolsBytes = 64 << 20 // 64 MiB
	guestToolsTimeout  = 3 * time.Minute
)

// installGuestTools stages the posted bundle and runs Guesthouse's installer on it.
func installGuestTools(w http.ResponseWriter, r *http.Request) {
	if !guestToolsMu.TryLock() {
		http.Error(w, "Guest tools are already being installed", http.StatusConflict)
		return
	}
	defer guestToolsMu.Unlock()

	var bundle toolsbundle.Bundle
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, maxGuestToolsBytes)).Decode(&bundle); err != nil {
		http.Error(w, "Invalid guest tools bundle: "+err.Error(), http.StatusBadRequest)
		return
	}
	if err := bundle.Validate(); err != nil {
		http.Error(w, "Invalid guest tools bundle: "+err.Error(), http.StatusBadRequest)
		return
	}

	answer, err := runGuestToolsInstall(r.Context(), &bundle)
	if err != nil {
		log.Printf("Guest tools install failed: %v", err)
		http.Error(w, "Guest tools install failed: "+err.Error(), http.StatusInternalServerError)
		return
	}
	log.Printf("Guest tools: %s", answer)
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(http.StatusOK)
	json.NewEncoder(w).Encode(map[string]string{"result": answer})
}

func runGuestToolsInstall(ctx context.Context, bundle *toolsbundle.Bundle) (string, error) {
	exe, err := os.Executable()
	if err != nil {
		return "", err
	}
	// Under Program Files only administrators can write, so nobody can swap a staged script.
	stage := filepath.Join(filepath.Dir(filepath.Dir(exe)), "guest-tools.staging")
	if err := os.RemoveAll(stage); err != nil {
		return "", fmt.Errorf("clear staging folder: %w", err)
	}
	defer os.RemoveAll(stage)
	if err := bundle.WriteTo(stage); err != nil {
		return "", err
	}
	script := filepath.Join(stage, "winboat-install.ps1")
	if err := os.WriteFile(script, guestToolsScript, 0o600); err != nil {
		return "", err
	}

	ctx, cancel := context.WithTimeout(ctx, guestToolsTimeout)
	defer cancel()
	cmd := exec.CommandContext(ctx, "powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
		"-File", script, "-Stage", stage, "-ToolsVersion", bundle.Version)
	output, err := cmd.CombinedOutput()
	text := strings.TrimSpace(string(output))
	if err != nil {
		return "", fmt.Errorf("%w: %s", err, text)
	}
	lines := strings.Split(text, "\n")
	return strings.TrimSpace(lines[len(lines)-1]), nil
}
