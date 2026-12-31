return {
	"catppuccin/nvim",
	name = "catppuccin",
	priority = 1000,
	config = function()
		require("catppuccin").setup({
			flavour = "mocha", -- Base dark theme to modify
			custom_highlights = function()
				return {
					-- Background and UI elements
					Normal = { fg = "#ffc3e3", bg = "#230019" },
					NormalFloat = { bg = "#0E0008" },
					NormalNC = { bg = "#0C0006" },
					LineNr = { fg = "#ffc3e3" },
					CursorLineNr = { fg = "#00FFFF", bold = true },
					TreesitterContext = { bg = "#230019" },
					TreesitterContextLineNumber = { bg = "#230019", fg = "#00FFFF" },
					StatusLine = { bg = "#43003f", fg = "#FBE0EA" },
					StatusLineNC = { bg = "#43003f", fg = "#FFAEDE" },
					TabLine = { bg = "#43003f" },
					TabLineSel = { bg = "#43003f", bold = true },

					-- Telescope colors
					TelescopePreviewBorder = { fg = "#ffc3e3" },
					TelescopeResultsBorder = { fg = "#ffc3e3" },
					TelescopePromptBorder = { fg = "#ffc3e3" },
					TelescopePromptTitle = { fg = "#ffc3e3" },
					TelescopeResultsTitle = { fg = "#ffc3e3" },
					TelescopePreviewTitle = { fg = "#ffc3e3" },
					TelescopePromptPrefix = { fg = "#ffc3e3" },
					TelescopePromptCounter = { fg = "#ffc3e3" },
					TelescopeMatching = { fg = "#ff8797" },
					TelescopeSelection = { bg = "None" },

					-- Notify colors
					NotifyERRORBorder = { fg = "#ffc3e3" },
					NotifyERRORBody = { fg = "#ffc3e3" },
					NotifyERRORTitle = { fg = "#ffc3e3" },
					NotifyERRORIcon = { fg = "#ffc3e3" },
					NotifyWARNBorder = { fg = "#FDD100" },
					NotifyWARNBody = { fg = "#FDD100" },
					NotifyWARNTitle = { fg = "#FDD100" },
					NotifyWARNIcon = { fg = "#FDD100" },
					NotifyINFOBorder = { fg = "#00ffd3" },
					NotifyINFOBody = { fg = "#00ffd3" },
					NotifyINFOTitle = { fg = "#00ffd3" },
					NotifyINFOIcon = { fg = "#00ffd3" },
					NotifyDEBUGBorder = { fg = "#FFFFFF" },
					NotifyDEBUGBody = { fg = "#FFFFFF" },
					NotifyDEBUGTitle = { fg = "#FFFFFF" },
					NotifyDEBUGIcon = { fg = "#FFFFFF" },
					NotifyLogTime = { fg = "#ffc3e3" },
					--["@markup.strong"] = { fg = "#ffffff" },
					--["@markup.heading.1.markdown"] = { fg = "#ffffff" },

					-- Syntax elements
					Comment = { fg = "#a000ff", italic = true },
					Keyword = { fg = "#ffc3e3" },
					Function = { fg = "#a000ff", bold = true },
					Type = { fg = "#FFC9DC" },
					String = { fg = "#00FFAC" },
					Number = { fg = "#FF2CA7" },
					Constant = { fg = "#FF92E1" },
					Special = { link = "@Keyword" },
					Identifier = { fg = "#a000ff" },
					PreProc = { fg = "#a000ff" },
					-- Links
					RustCommentLine = { link = "@comment" },

					-- Treesitter
					["@variable"] = { fg = "#FDD100" },
					["@parameter"] = { fg = "#00DEFF" },
					["@function"] = { fg = "#FDD100", bold = true },
					["@method"] = { fg = "#FFD6DB", bold = true },
					["@keyword"] = { fg = "#ffc3e3", italic = false },
					["@property"] = { fg = "#CF35BB" },
					["@field"] = { fg = "#FDD100" },
					["@type"] = { fg = "#FFC9DC" },
					["@operator"] = { fg = "#ffc3e3" },
					["@comment"] = { fg = "#a000ff", italic = true },
					["@macro"] = { fg = "#FF32A6" },
					["@type.builtin"] = { fg = "#A100FF", bold = true },
					-- Links
					["@lsp.typemod.macro.defaultLibrary.rust"] = { link = "@macro" },
					["@lsp.type.variable"] = { link = "@variable" },
					["@lsp.type.comment.rust"] = { link = "Comment" },
					["@lsp.type.macro.rust"] = { link = "@macro" },
					["@lsp.typemod.function.macro.rust"] = { link = "@function.macro" },
				}
			end,
			integrations = {
				cmp = true,
				treesitter = true,
				telescope = true,
				mason = true,
				which_key = true,
				lsp_trouble = true,
			},
		})

		vim.cmd([[colorscheme catppuccin]])
	end,
}
