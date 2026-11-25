-- Вызывается 20 раз в секунду для каждого выбранного в GUI объекта, который в кадре.
-- o: label, kind, x, y (пиксели окна), dist, rarity ("common"|"uncommon"|"rare"|"unknown")
-- Возвращает список команд: {t="circle",x,y,r,color=0xRRGGBB} и {t="text",x,y,s,color=0xRRGGBB}.
local colors = { common = 0xD3D3D3, uncommon = 0x70CFEF, rare = 0xFFD778, unknown = 0xA6BDC3 }

function on_frame(objs)
  local nearest
  for _, o in ipairs(objs) do
    if not nearest or o.dist < nearest.dist then nearest = o end
  end
  local out = {}
  for _, o in ipairs(objs) do
    local c = (o == nearest) and 0xFF0000 or colors[o.rarity] -- ближайший ко мне: красная метка
    out[#out + 1] = { t = "circle", x = o.x, y = o.y, r = (o == nearest) and 10 or 6, color = c }
    out[#out + 1] = { t = "text", x = o.x, y = o.y - 14, s = o.label .. "  " .. math.floor(o.dist), color = c }
  end
  return out
end
