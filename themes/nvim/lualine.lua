return {
	"nvim-lualine/lualine.nvim",
	dependencies = { "nvim-tree/nvim-web-devicons" },
	config = function()
		local devicons = require("nvim-web-devicons")
		require("lualine").setup({
			options = {
				component_separators = "",
				section_separators = { left = "", right = "" },
				globalstatus = true,
				theme = {
					normal = {
						a = { bg = "#FF9F92", fg = "#64002F" },
						b = { bg = "#1c0b16" },
						c = { bg = "#1c0b16" },
						x = { bg = "#1c0b16" },
						y = { bg = "#1c0b16" },
						z = { bg = "#1c0b16" },
					},
					insert = {
						a = { bg = "#9CC000", fg = "#2C4C1F" },
						b = { bg = "#1c0b16" },
						c = { bg = "#1c0b16" },
						x = { bg = "#1c0b16" },
						y = { bg = "#1c0b16" },
						z = { bg = "#1c0b16" },
					},
					visual = {
						a = { bg = "#FF7BB5", fg = "#4C1E7F" },
						b = { bg = "#1c0b16" },
						c = { bg = "#1c0b16" },
						x = { bg = "#1c0b16" },
						y = { bg = "#1c0b16" },
						z = { bg = "#1c0b16" },
					},
					replace = {
						a = { bg = "#F683AB", fg = "#6A002D" },
						b = { bg = "#1c0b16" },
						c = { bg = "#1c0b16" },
						x = { bg = "#1c0b16" },
						y = { bg = "#1c0b16" },
						z = { bg = "#1c0b16" },
					},
					command = {
						a = { bg = "#DBAB6D", fg = "#5C4B1B" },
						b = { bg = "#1c0b16" },
						c = { bg = "#1c0b16" },
						x = { bg = "#1c0b16" },
						y = { bg = "#1c0b16" },
						z = { bg = "#1c0b16" },
					},
					inactive = {
						a = { bg = "#1c0b16" },
						b = { bg = "#1c0b16" },
						c = { bg = "#1c0b16" },
						x = { bg = "#1c0b16" },
						y = { bg = "#1c0b16" },
						z = { bg = "#1c0b16" },
					},
				},
			},
			sections = {
				-- Left bubble-style mode indicator
				lualine_a = {
					{
						"mode",
						fmt = function(str)
							return "  " .. str .. " "
						end,
						separator = { left = "", right = "" },
						padding = 0,
					},
				},

				-- Git info + language logo + filename
				lualine_b = {
					{
						"branch",
						icon = "",
						color = { bg = "#1c0b16", fg = "#FFD9E2" },
					},
					{
						"diff",
						symbols = { added = " ", modified = " ", removed = " " },
						color = { bg = "#1c0b16", fg = "#FFCBA7" },
					},
					{
						function()
							local ft = vim.bo.filetype
							-- Use nvim-web-devicons to get the icon
							local icon, color =
								devicons.get_icon_color(vim.fn.expand("%:t"), vim.fn.expand("%:e"), { default = true })

							-- If no icon is found, fallback to uppercase filetype
							if not icon or icon == "" then
								return ft:upper()
							end

							-- Return the icon with custom color
							return icon
						end,
						color = { bg = "#1c0b16", fg = "#FFA89E" },
					},
					{
						"filename",
						path = 1,
						color = { bg = "#1c0b16", fg = "#FFE7ED" },
					},
				},

				lualine_c = {
					{
						"diagnostics",
						sources = { "nvim_diagnostic" },
						symbols = { error = " ", warn = " ", info = " ", hint = "󰠠 " },
						colored = true,
						color = { bg = "#1c0b16" },
					},
				},

				lualine_x = {
					{
						function()
							return require("screenkey").get_keys()
						end,
						-- LSP server name
						function()
							local clients = vim.lsp.get_clients()
							if next(clients) == nil then
								return "No LSP"
							end

							local client_names = {}
							for _, client in ipairs(clients) do
								-- Check if the client is attached to the current buffer
								local bufnr = vim.api.nvim_get_current_buf()
								local is_attached = false
								for _, buf_id in ipairs(vim.lsp.get_buffers_by_client_id(client.id)) do
									if bufnr == buf_id then
										is_attached = true
										break
									end
								end

								if is_attached then
									table.insert(client_names, client.name)
								end
							end

							return " " .. table.concat(client_names, ", ")
						end,
						color = { bg = "#1c0b16", fg = "#FF19C4" },
						sepatator = { left = "", right = "" },
					},
				},

				lualine_y = {
					{
						"location",
						color = { bg = "#1c0b16", fg = "FF9999" },
					},
					{
						"progress",
						fmt = function(str)
							return str .. " "
						end,
						color = { bg = "#1c0b16", fg = "#FFE7ED" },
						padding = 0,
					},
				},

				lualine_z = {
					{
						"encoding",
						fmt = function(str)
							return ": " .. str
						end,
						color = { bg = "#1c0b16", fg = "#FFD9E2" },
					},
					{
						"fileformat",
						symbols = {
							unix = "I use arch btw ",
							dos = "I use arch btw ",
							mac = "I use arch btw ",
						},
						color = { bg = "#1c0b16", fg = "#FFA89E" },
					},
				},
			},
		})
	end,
}
