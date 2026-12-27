//go:build windows

package main

import (
	"context"
	_ "embed"
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"os/exec"
	"time"
)

//go:embed gpudrivers.ps1
var gpuDriversScript string

const gpuDriversTimeout = 20 * time.Second

type gpuDrivers struct {
	Nvidia   bool `json:"nvidia"`   // NVIDIA's driver files
	Display  bool `json:"display"`  // GuesthouseDisplay
	Identity bool `json:"identity"` // render driver package for NVIDIA's PCI number
}

// getGpuDrivers says which shared GPU drivers are installed.
func getGpuDrivers(w http.ResponseWriter, r *http.Request) {
	found, err := readGpuDrivers(r.Context())
	if err != nil {
		log.Printf("GPU driver check failed: %v", err)
		http.Error(w, "GPU driver check failed: "+err.Error(), http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(http.StatusOK)
	json.NewEncoder(w).Encode(found)
}

func readGpuDrivers(ctx context.Context) (gpuDrivers, error) {
	ctx, cancel := context.WithTimeout(ctx, gpuDriversTimeout)
	defer cancel()
	var found gpuDrivers
	output, err := exec.CommandContext(ctx, "powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
		"-Command", gpuDriversScript).Output()
	if err != nil {
		return found, err
	}
	if err := json.Unmarshal(output, &found); err != nil {
		return found, fmt.Errorf("unexpected answer %q: %w", output, err)
	}
	return found, nil
}
