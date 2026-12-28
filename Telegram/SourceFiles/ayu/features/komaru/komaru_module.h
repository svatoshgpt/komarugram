// This is the source code of KomaruGram for Desktop.
//
// Dynamic loader and hot-updater for komaru_core.dll (Rust core module).
// Loads an updated komaru_core.dll from tdata/komaru_modules/ when present and
// ABI-compatible, transparently falling back to the statically linked core.
#pragma once

#include <komaru_core.h>

namespace KomaruModule {

struct ApiTable {
	uint32_t version = 0;
	bool dynamicLoaded = false;

	size_t (*rateCompletionEx)(
		const char *query,
		size_t size,
		const char *defaultCurrency,
		size_t defaultCurrencySize,
		uint8_t imperial,
		KomaruRateLookup lookup,
		void *context,
		char *out,
		size_t capacity) = nullptr;

	void (*colorFind)(
		const uint16_t *text,
		size_t size,
		KomaruColorSink sink,
		void *context) = nullptr;

	uint64_t (*packOwnerId)(uint64_t id) = nullptr;

	uint8_t (*hwBudgetAcquire)(size_t key, uint32_t width, uint32_t height) = nullptr;
	void (*hwBudgetRelease)(size_t key) = nullptr;
};

[[nodiscard]] const ApiTable &Api();
void CheckForUpdates();

} // namespace KomaruModule
