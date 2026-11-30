{ inputs, stdenv }: inputs.llm.packages.${stdenv.hostPlatform.system}.antigravity-cli
